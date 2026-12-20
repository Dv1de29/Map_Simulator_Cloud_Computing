# Multiplayer Design

Status: **draft for discussion**. This document describes how Empire Simulation Map becomes a turn-based multiplayer game on Azure while meeting every cloud requirement in [README.md](README.md) and staying within a Student credit budget.

---

## 1. Game loop in one paragraph

Players join a game, choose their empire's terrain costs, and place a capital on a shared map. Each turn, every player queues **orders** (expand, build a city, improve the economy, ...) and presses **Play Turn**. The turn closes when every player has committed or the **turn deadline** expires (missing players simply pass). The server then resolves all orders of that turn **simultaneously** using the deterministic Rust engine, stores the new authoritative state, and sends each player **only what their empire can see**. Clients use the same Rust/WASM engine to replay and animate the result, render the map, and preview future orders. Players also interact through **war and diplomacy**. The game ends when an empire controls the **victory percentage** of the map set by the host before the game starts.

---

## 2. The original proposal and what changes

**Original idea (pure lockstep).** The server only collects and orders actions and broadcasts the full action list; every client applies the actions with the deterministic WASM engine. The server never simulates.

This is the classic RTS "deterministic lockstep" model. It is cheap, but it conflicts with three of our goals:

| Problem | Why lockstep can't solve it |
|---|---|
| **Fog of war** ("the user only sees what is available to their empire") | To simulate deterministically, every client must hold the *full* state and *all* actions. Hidden information is then only hidden in the UI; anyone can read it from browser memory or the network tab. |
| **Validation** ("allowing each action when it's the case") | Deciding whether an order is legal (enough gold? is the tile adjacent? is the tile already taken?) requires knowing the state. A server that never simulates cannot validate. |
| **README requirement** ("Azure Function executes the heavy terrain penalty calculations") | If clients do all the math, the Function has nothing meaningful to do, and the cloud architecture becomes decorative. |

Pure lockstep has two further weaknesses: a reconnecting player must replay the entire game history, and a single engine difference between browsers silently desyncs a player forever.

**Proposed model (server-authoritative and deterministic).** We keep the user's core idea of one deterministic engine shared by all and the server as the single source of truth, and add one thing: **the server runs the engine too.**

| Responsibility | Server (Azure Function) | Client (browser WASM) |
|---|---|---|
| Collect orders, enforce deadline | ✅ | |
| Validate orders | ✅ authoritative | ✅ instant feedback (same rules) |
| Order and resolve actions | ✅ authoritative | |
| Store full state | ✅ (Blob snapshots + SQL log) | |
| Compute per-player visibility | ✅ | |
| Replay/animate the resolved turn | | ✅ using the visible events |
| Preview "what if" for own orders (expansion cost, distance heat map) | | ✅ |
| Rendering (rayon pixel buffers) | | ✅ |

Since both sides run the **same engine compiled to the same WASM target** (see §8), the client's previews match the server's results exactly for uncontested actions. Results differ only when another player interferes, and that is exactly the information the server reveals afterwards.

---

## 3. Turn lifecycle

```mermaid
sequenceDiagram
    participant C as Client (React + WASM)
    participant API as API (App Service)
    participant SQL as Azure SQL
    participant SB as Service Bus (session = gameId)
    participant T as Timer Function
    participant F as Resolver Function
    participant B as Blob Storage

    C->>API: PUT /games/{id}/turns/{n}/orders (Entra token)
    API->>SQL: validate membership + turn open, upsert orders, mark ready
    alt all players ready
        API->>SB: ResolveTurn {gameId, n}  (MessageId = gameId:n)
    end
    T->>SQL: every minute: turns past deadline?
    T->>SB: ResolveTurn {gameId, n}  (duplicate detection drops repeats)
    SB->>F: ResolveTurn (one game at a time per session)
    F->>SQL: Turn n: Open → Resolving (rowversion check, idempotent)
    F->>B: load state snapshot n
    F->>F: engine.apply_turn(state, orders, seed) → state n+1, events
    F->>B: save snapshot n+1 + per-player views
    F->>SQL: events, state hash, Turn n Resolved, Turn n+1 Open + deadline
    C->>API: GET /games/{id} (poll) → turn n resolved
    C->>API: GET /games/{id}/turns/{n}/view
    API->>B: read my view (via private endpoint)
    API-->>C: visible events + view diff
    C->>C: WASM replays events, renders, reconciles with view
```

### Turn states
`Open` → (all ready **or** deadline) → `Resolving` → `Resolved` (next turn `Open`)

### Rules
- **Orders are editable** until the turn leaves `Open`. "Play Turn" sets `ready = true`, and changing orders resets it.
- **Deadline** is per game (e.g. 30 s for live demos, 24 h for async play). Server clock only.
- **Missing players pass.** After *K* consecutive missed turns (configurable), the host may kick the player or their empire goes idle.
- **Idempotency.** Every request carries `turnNumber`; orders for a closed turn are rejected with `409`. Two triggers (all-ready plus timer) can both enqueue a resolve. Service Bus duplicate detection and the SQL status transition make this harmless.

---

## 4. Resolving a turn deterministically

Resolving orders sequentially (first submitted wins) rewards fast clicking and depends on network timing. Instead, a turn is resolved **simultaneously, in fixed phases**:

1. **Validate.** Each player's orders are checked against the *start-of-turn* state. Invalid orders are dropped and reported back with a reason.
2. **Diplomacy.** Treaty responses and war declarations from this turn are recorded. They take effect at the **start of the next turn** (see §4.2), so nobody is attacked in the same turn war is declared.
3. **Economy.** Income is collected from owned tiles and cities (resource values already exist in `rresource.rs`).
4. **Build.** Cities and improvements are created. These can't conflict, because you can only build on your own tiles.
5. **Modifiers.** Bonuses gained or lost this turn are updated and each empire's effective costs are recomputed (§4.1).
6. **Expansion and conquest.** All players' expansion orders run **together** through one multi-source priority queue (a generalisation of the existing `auto_grow`). Neutral tiles and, for empires at war, enemy tiles can be claimed. A contested tile goes to the empire that reaches it at the lowest cost.
7. **Tie-break.** On equal cost, use the **initiative order**: seats rotated by turn number (`(seat + turn) % players`). This is fair over time and fully deterministic.
8. **Upkeep.** Territory and city upkeep is paid. Bankrupt empires lose their farthest tiles.
9. **Elimination and victory.** Eliminated empires are removed and the victory condition is checked (§4.3).
10. **Visibility.** Each empire's visible tiles are recomputed, including allied vision.

Randomness, if we ever need it, comes from a PRNG seeded with `hash(gameId, turnNumber)`, never from the clock.

### Draft order types
| Order | Parameters | Notes |
|---|---|---|
| `PlaceCapital` | tile | Turn 0 only |
| `SetBorder` | border tiles, stance (Attack / Hold) | Marks a part of the empire's border for this turn. Expand grows from Attack parts (and captures enemy land at war); Hold tiles are costlier for enemies to capture. The Defend stance was dropped |
| `Expand` | budget (one per turn) | Claims tiles cheapest first from the Attack border parts until the budget is spent; cost = effective terrain path cost. Enemy tiles allowed only at war (with defence multiplier) |
| `BuildCity` | tile | Owned, liveable tile; extends vision and income radius |
| `ImproveEconomy` | city, improvement type | E.g. farm/mine/port; boosts specific resources and may grant cost modifiers |
| `DeclareWar` | target empire | Effective next turn; not allowed during a truce |
| `ProposeTreaty` | target empire, treaty type (`Peace`, `Alliance`) | `Peace` ends a war. `Alliance` invites the target into the proposer's alliance, or forms a new one. Visible to the target in their next diff |
| `RespondTreaty` | proposal id, accept/reject | Accepted treaty is effective next turn |
| `LeaveAlliance` | none | Leaves the current alliance; relations with former allies drop to `Peace` next turn |

Gameplay numbers (costs, income, upkeep, defence) are out of scope for this document.

### 4.1 Empire costs and bonuses

Every empire picks its **base terrain costs** in the lobby (the existing sliders, one value per terrain type). These are **fixed for the whole game**. Bonuses are stored separately as **modifiers**, and the effective costs are always **derived** from base plus modifiers. They are never overwritten.

```
Empire.baseCosts  = [unknown, water, river, plain, mountain, desert, forest, ice]   // fixed at start
Empire.modifiers  = [
  { id, source: "Resource:Coal",        terrain: Mountain, addPct: -10, expiresTurn: null },
  { id, source: "City:48213/Highlands", terrain: Mountain, addPct: -20, expiresTurn: null },
  { id, source: "Event:Drought",        terrain: Desert,   addFlat: +15, expiresTurn: 18 },
]
```

**Effective cost** for one terrain, using integer maths only:
```
flat = sum(addFlat of active modifiers for this terrain)
pct  = sum(addPct  of active modifiers for this terrain)
effective = max(1, (base + flat) * max(10, 100 + pct) / 100)
```

Why derive instead of overwriting:
- **Bonuses can be lost or expire.** Losing a city or a resource tile removes its modifier, and the cost returns exactly to where it should be.
- **Order doesn't matter.** Flat values and percentages are each **summed** before being applied once, so the result doesn't depend on the order bonuses were gained in. Chaining multipliers with integer rounding would.
- **Explainable.** The UI can show *Mountain 80 → 56 (Coal −10%, Highlands city −20%)*.
- **Replayable.** Any turn's numbers can be rebuilt from base costs plus modifiers.

The engine recomputes `effectiveCosts` once per turn in the Modifiers phase and caches it in the state. That cache is derived data: it isn't sent to clients, and it's always rebuilt rather than trusted.

**Sources of modifiers (draft):** controlled resources (e.g. Coal → cheaper mountains, Fish → cheaper water), city improvements (e.g. port → cheaper water), alliances (e.g. cheaper movement through allied river tiles), and temporary events. Caps on `pct` (here, never below 10% of base) stop costs from reaching zero.

**Visibility:** your own base costs and modifiers are private. Other players see an empire's modifiers only if the setting `revealModifiers` is on.

### 4.2 War and diplomacy

Each pair of empires has exactly one **relation**, stored in the game state.

**Alliances are groups, not pairs.** An empire belongs to at most one alliance, and all members of an alliance are allied with each other. This avoids chains (A allied with B, B allied with C, but A at peace with C) and gives shared victory (§4.3) a clear meaning. An alliance invitation must be accepted by the invited empire. Joining an existing alliance also needs the agreement of its members (draft rule: no member rejects within the proposal window). Members of the same alliance can't declare war on each other.

| Relation | Can claim each other's tiles | Shared vision | How it starts | How it ends |
|---|---|---|---|---|
| `Peace` (default) | ❌ | ❌ | Game start, accepted peace treaty, leaving an alliance | `DeclareWar` (unless in truce) or accepted alliance |
| `War` | ✅ | ❌ | `DeclareWar` | Accepted peace treaty |
| `Alliance` | ❌ | ✅ (if `alliedVision` setting is on) | Both empires in the same alliance group | Either one leaves the alliance (`LeaveAlliance`) |

Rules:
- **Every diplomatic change takes effect at the start of the next turn.** A declaration in turn *n* shows up in every player's turn-*n* diff, and fighting starts in turn *n+1*. This keeps simultaneous resolution fair and gives the target one turn to react.
- **Truce.** After peace is signed, war can't be declared again for `truceTurns` turns (game setting).
- **Betrayal costs time.** Going from alliance to war needs `LeaveAlliance` (→ `Peace`) and then `DeclareWar`, so it takes at least two turns.
- **Proposals** stay pending until the target responds or `proposalExpiryTurns` passes.
- **Relations are public.** Everyone can see who is at war with or allied to whom. The *content* of pending proposals is visible only to the two parties.

**Conquest (draft; details decided during implementation):**
- At war, enemy tiles can be claimed by `Expand`. The cost of claiming one is `effective terrain cost × defence multiplier`, and the defence multiplier grows with the defender's **zone of control** on that tile (0–100: highest near the capital and cities, lowest on remote land), so frontier land is easier to capture than the core.
- The defence multiplier is higher near enemy cities and highest at the capital.
- Losing a city removes the modifiers that city granted.

**Capital relocation and full capture:**
- When the capital is captured, the empire **moves its capital to its next biggest city** at the end of that turn's resolution. The empire keeps playing.
- Every city carries a **capture weight**, a percentage of the empire's **capture threshold**. The capital and larger cities weigh more.
- Each city captured by enemies adds its weight to the empire's **captured total**.
- When the captured total reaches the capture threshold, the empire is **fully captured** and eliminated. Its remaining tiles become neutral.
- An empire with no cities left is also fully captured.
- Open for implementation: exact weights (by city size or level?), the threshold value (fixed or a game setting), whether recapturing a city lowers the captured total, and how "biggest city" is measured and tie-broken.

Data this adds to the engine state, per empire:
```
Empire.capitalCity   = cityId          // changes on relocation
Empire.capturedTotal = integer %       // sum of weights of cities lost to enemies
City.captureWeight   = integer %       // derived from size/level, rule TBD
```

**Diplomatic chat (stretch).** Free-text messages between players go through the API and are stored in SQL, separate from orders. They are delivered by polling or Web PubSub. Chat is not part of the deterministic game state.

### 4.3 Victory

- The host sets `victoryPercent` (e.g. 10–75%, default 40%) in the lobby. It's stored with the game settings and can't change after the game starts.
- Map share is `owned liveable tiles / total liveable tiles`. Water and unknown tiles don't count, since they can never be owned.
- **Allies win together.** An alliance's share is the **combined share of all its members**. When it reaches `victoryPercent`, every member of that alliance wins. An empire not in an alliance counts as an alliance of one.
- The condition is checked at the end of every turn resolution, after diplomatic changes take effect. If several alliances or empires cross the threshold in the same turn, the highest combined share wins, then the initiative order of the lowest seat in each.
- Each empire's share and each alliance's combined share are public, so players can see who is close to winning and react (e.g. by forming a rival alliance).
- If only one empire or one alliance remains, it wins regardless of share.
- **Guard against instant wins:** without a limit, players could all join one alliance and win immediately. The `maxAllianceSize` game setting caps how many empires one alliance can have (default: half of the players, rounded down; minimum 2). An invitation that would exceed the cap is rejected during validation.

---

## 5. What each player sees (fog of war)

- **Terrain is public.** The map file is known to everyone. This keeps views small and the client can always render the base map.
- **Visible tiles** are owned tiles plus radius *R*, with a larger radius around cities.
- **Inside vision:** ownership, cities, resources.
- **Outside vision:** nothing beyond terrain. As an optional extra, clients can keep "last seen" information locally.
- **Allied vision:** if the `alliedVision` setting is on, allies see each other's visible tiles.
- **Public empire info:** name, colour, player name, turn-ready status, map share (%), diplomatic relations.
- **Private empire info:** treasury, army, orders, base costs and modifiers (unless `revealModifiers` is on), pending proposals (only the two parties see them), cities outside your vision.

The server produces one **view** per player per turn, consisting of visible events plus a diff of the visible tiles. The client never receives the full state. Before the game ends, a spectator or replay mode would need the full log, which only the server holds.

---

## 6. Putting it together: one turn, client and server

This section combines the original lockstep idea with the server-side engine.

**Kept from the original idea**
- One deterministic Rust engine is the rulebook for everyone.
- Players commit orders and press Play Turn; the turn closes when all are ready or the time cap expires.
- The server collects and orders the actions, decides which are allowed, and is the only source of truth.
- The client does the visual work (simulating, animating, rendering) with the WASM engine.

**Added by the modification**
- The server also *runs* the engine once per turn to produce the authoritative result.
- Instead of broadcasting every player's raw orders, the server sends each player **only the changes their empire can see**.

### 6.1 The map is sent once, then only changes

| Data | Sent when | Typical size |
|---|---|---|
| Terrain map (`maps/{mapId}.txt`) | Once per game, as a static file the browser caches | 55–330 KB raw, ~20–60 KB gzipped |
| Full view (everything my empire can see right now) | On join, on reconnect, or after a hash mismatch | Tens of KB compressed (territories are large same-owner blocks) |
| Orders (client → server) | Every turn | < 1 KB |
| Turn diff (server → client) | Every turn | A few KB |

The terrain never changes during a game, so it is never re-sent. Ownership, cities and economy change every turn, but only the changed tiles travel.

### 6.2 A turn, step by step

**1. Planning (client only, turn is `Open`)**
- The player clicks on the map to queue orders: expand toward a tile, build a city, improve the economy.
- The client WASM engine runs `validate` and **previews** each order against the player's current view: path cost, tiles that would be claimed, gold left. The preview is exact unless another empire interferes.
- Nothing is sent yet; the player can change their plan freely.

**2. Commit (client → API)**
- Pressing Play Turn sends the order list:
  ```json
  PUT /games/42/turns/12/orders
  {
    "orders": [
      { "type": "SetBorder", "tiles": [51230, 51231, 51232], "stance": "Attack" },
      { "type": "Expand", "budget": 200 },
      { "type": "BuildCity", "tile": 48213 }
    ],
    "ready": true
  }
  ```
- The API checks the Entra token, seat, turn number and payload shape, stores the orders in SQL and replies `202 Accepted`.
- The client shows "Waiting for other players (2/4 ready, 0:45 left)". Who is ready is public; what they ordered is not.
- Until the turn closes, the player may still edit and resubmit; this resets `ready`.

**3. Resolve (server only)**
- When everyone is ready or the deadline passes, a `ResolveTurn` message goes to Service Bus.
- The resolver Function loads the snapshot, then runs `apply_turn` with all players' orders in the fixed phase order of §4. This is where actions are **ordered and allowed or rejected**.
- While resolving, the engine records every change: tiles claimed, in the order they were claimed; cities built; gold changes; rejected orders and why.
- For each player, `view_for` filters those changes down to what that empire can see, and the Function writes one diff per player plus that player's `view_hash`.

**4. Receive (API → client)**
- The client notices the turn is resolved (polling, or a Web PubSub push) and fetches its diff:
  ```json
  GET /games/42/turns/12/view
  {
    "turn": 12,
    "tiles": [[48213, 2], [48214, 2], [48302, 3], [49010, 0]],
    "cities": [{ "tile": 48213, "owner": 2, "level": 1 }],
    "me": { "gold": 340, "income": 55 },
    "orderResults": [
      { "index": 0, "status": "partial", "claimed": 118, "reason": "contested by Empire 3" },
      { "index": 1, "status": "ok" }
    ],
    "visibility": { "added": [[50100, 50140]], "removed": [] },
    "viewHash": "9f3a6c21"
  }
  ```
  - `tiles` are `[tileIndex, newOwner]` pairs, **in the order they were claimed**, visible tiles only.
  - `orderResults` explains, for this player's own orders only, what happened and why.
  - `visibility` lists tile ranges that entered or left this player's vision.

**5. Apply and animate (client only)**
- The WASM engine applies the diff to the local view with `apply_diff`.
- Since tiles arrive in claim order, the client can animate expansion as a wave without knowing other empires' orders.
- The engine re-renders ownership and resource layers using the existing parallel pixel buffers.
- The client computes `view_hash` locally and compares it with `viewHash`. If they match, the next turn's planning starts. If not, the client fetches the full view once (`GET /games/{id}/view/latest`) and continues. A dropped request can never leave a player's map permanently wrong.

### 6.3 Who runs the engine, and for what

| Engine call | Client (browser) | Server (Function) |
|---|---|---|
| `validate` | Instant feedback while planning | Authoritative check before resolving |
| Previews (path cost, distance heat map) | ✅ | |
| `apply_turn` | | ✅ once per turn, full state |
| `view_for` | | ✅ once per player per turn |
| `apply_diff` | ✅ | |
| `view_hash` | ✅ verify | ✅ produce |
| Rendering | ✅ | |

Engine code is shared, and so is the bill for compute: the browser does everything visual for free, and the cloud does a short, cheap authoritative resolve (see §9).

### 6.4 Reconnecting and late loading

- A returning player first loads the terrain (usually from the browser cache), then fetches `view/latest`, which is the full view for the newest resolved turn.
- No history replay is needed; turn diffs resume from there.
- If the player missed turns while away, those turns count as passes (§3).

### 6.5 Optional: pure lockstep in open-map games

In a game with **fog of war turned off**, there is nothing to hide, so the original idea can be used directly:
- The server sends the full list of accepted, ordered orders for the turn instead of a diff.
- Every client runs `apply_turn` itself on the full state, exactly as in the original proposal.
- The server still resolves the turn, to validate orders and to produce the authoritative `state_hash`. Clients compare against that hash, and a mismatch triggers a full-state reload.

This mode makes a good presentation comparison: the same engine runs in the browser and in the cloud, and the hashes show they agree.

---

## 7. Azure mapping

Every README service has a concrete multiplayer role:

| README service | Multiplayer role |
|---|---|
| **Entra ID** | Player login; `oid` claim identifies the player |
| **Static Web Apps (Free)** | React + WASM frontend. Needs `staticwebapp.config.json` with COOP/COEP headers for threaded WASM |
| **App Service (B1)** | API: lobbies, orders, polling, serving views. VNet-integrated |
| **Service Bus (Standard)** | `resolve-turn` queue with **sessions** (`sessionId = gameId`) so turns of one game never resolve concurrently, plus **duplicate detection** |
| **Azure Functions (Flex Consumption)** | *Resolver* (Service Bus trigger, runs the engine) and *Deadline* (timer trigger) |
| **Azure SQL (serverless / free offer)** | Users, games, seats, turns, orders, events, state hashes |
| **Blob Storage** | Map files, full state snapshots per turn, per-player views |
| **VNet + NSG + Private Endpoints + Private DNS** | SQL and Blob reachable only from App Service and Functions. The browser never touches Blob directly, so the API proxies views |
| **Managed Identity** | API and Functions authenticate to SQL, Blob and Service Bus without secrets. Service Bus has local (SAS) auth disabled |
| **Key Vault** | Any remaining secrets (e.g. Entra client secret if needed), referenced from app settings |
| **Application Insights / Azure Monitor** | Turn resolution duration, invalid-order rate, desync reports, queue depth |
| **Terraform + GitHub Actions** | One-command deploy/teardown; OIDC federated login, no stored credentials |

### Data model (SQL)
```
Users        (Id, EntraOid UNIQUE, DisplayName, CreatedAt)
Games        (Id, MapId, Status[Lobby|Running|Finished], CurrentTurn, HostUserId,
              EngineVersion, SettingsJson, WinnerSeat, RowVersion)
              -- SettingsJson: { victoryPercent, turnDurationSec, maxPlayers, fogOfWar,
              --                 alliedVision, revealModifiers, truceTurns, proposalExpiryTurns,
              --                 maxAllianceSize, captureThreshold }
              -- locked when Status leaves Lobby
GamePlayers  (GameId, Seat, UserId, EmpireName, Color, BaseCostsJson, Status, MissedTurns)
              -- BaseCostsJson fixed at start; modifiers and relations live in the state snapshot
ChatMessages (Id, GameId, FromSeat, ToSeat NULL = public, Body, SentAt)   -- stretch
Turns        (GameId, TurnNumber, Status[Open|Resolving|Resolved], OpenedAt, Deadline,
              ResolvedAt, StateBlobPath, StateHash, RowVersion)
Orders       (GameId, TurnNumber, Seat, PayloadJson, Ready, UpdatedAt)  -- PK (GameId, TurnNumber, Seat)
TurnEvents   (GameId, TurnNumber, Seq, PayloadJson)                     -- full log, server-only
```

### Blob layout
```
maps/{mapId}.txt
games/{gameId}/state/{turn}.bin           full authoritative state (server-only)
games/{gameId}/views/{turn}/{seat}.json   what that player is allowed to see
```
A snapshot is stored for every turn. That costs pennies at this scale, makes reconnecting instant (load the latest view, no history replay) and gives free **replays** for the presentation.

### API surface
```
POST /games                               create lobby
GET  /games                               list my/open games
POST /games/{id}/join                     take a seat
POST /games/{id}/start                    host starts → turn 0 opens
GET  /games/{id}                          meta, current turn, deadline, who is ready (not what)
PUT  /games/{id}/turns/{n}/orders         submit/replace my orders, set ready
GET  /games/{id}/turns/{n}/view           my view for a resolved turn
GET  /games/{id}/view/latest              reconnect: latest view
```

### Notifications
- **MVP:** clients poll `GET /games/{id}` every 3–5 s while waiting. The API caches game status in memory (single B1 instance), so polling doesn't keep serverless SQL awake.
- **Stretch:** Azure Web PubSub on the **Free tier** (20 concurrent connections, 20k messages/day) pushes "turn resolved" events. That is enough for a demo.

---

## 8. Engine changes (Rust)

1. **One engine, one target.** The resolver Function runs the **same crate compiled to single-threaded WASM** inside a Node.js Function. Game logic doesn't need rayon, which is only used for rendering. Client and server then execute the identical instruction set, which removes native-vs-WASM differences entirely. (Alternative: a native Rust build as a Functions custom handler. We need to confirm Flex Consumption supports it.)
2. **Feature flags:** `client` (wasm-bindgen-rayon, render buffers, console logging) vs `server` (no threads, no DOM).
3. **New entry points:**
   - `apply_turn(state, orders, seed) -> (state, events)`, where events record tile claims in claim order
   - `view_for(state, events, seat) -> (View, Diff)`
   - `apply_diff(view, diff) -> View` (client)
   - `validate(state_or_view, seat, orders) -> Vec<Result>`
   - `state_hash(state) -> u64` and `view_hash(view) -> u64` (explicit algorithm such as xxHash, not `DefaultHasher`)
   - `serialize/deserialize(state)`
4. **Determinism rules:**
   - Game logic uses integers only. Floats are allowed only in rendering (`heat_map_color`).
   - Never iterate a `HashMap`/`HashSet` in game logic; use `BTreeMap` or `Vec` indexed by seat.
   - Effective costs are always derived from `baseCosts` plus summed modifiers (§4.1); `Empire.costs` in today's code becomes `baseCosts` and `effectiveCosts`.
   - Relations are stored as a fixed `players × players` matrix in the state, not a map. Alliance membership is a `Vec<Option<AllianceId>>` indexed by seat, and the matrix is kept consistent with it.
   - Add an explicit tie-break (`empire_id`/initiative) to `AutoGrowState` and `State` ordering, so contested tiles follow the rule in §4 rather than heap internals.
   - No clock, no unseeded randomness.
   - Each game pins its `EngineVersion`. A client running a different engine version must reload.
5. **Desync detection.** In no-fog games, clients may send their computed `state_hash` back and the server logs mismatches to App Insights. In fog games, clients reconcile against the server view instead.
6. **Bug to fix first:** `import_resource_data` appends to `resources` instead of replacing it.

---

## 9. Cost impact

Multiplayer adds almost nothing to the bill. The fixed cost is the README's baseline infrastructure, not player traffic:

| Item | Multiplayer extra |
|---|---|
| Service Bus messages | 1 message per game-turn (Standard includes millions) |
| Functions executions | 1 resolve per game-turn + 1 timer tick/minute, well within free grant |
| SQL | A few small tables; polling absorbed by API cache |
| Blob | KB-sized snapshots and views per turn |
| Web PubSub (stretch) | Free tier |
| Resolver compute | ~2 GB-s per turn (generous estimate) against a free grant of ~100k GB-s/month, so roughly 50k turns/month free |
| Bandwidth | Per-turn diffs of a few KB; terrain sent once per game. Well within free egress/bandwidth allowances |

Budget rules:
- `terraform destroy` whenever not developing or demoing.
- No Premium tiers (Service Bus, Functions, App Service).
- Alert at 50% / 80% of the monthly budget in Azure Cost Management.

---

## 10. Delivery plan

| Phase | Scope | Proves |
|---|---|---|
| **1. MVP** | 2 players, no fog, polling, orders: `PlaceCapital` + `Expand`; server-authoritative resolve | Full Azure pipeline end to end |
| **2. Economy and victory** | `BuildCity`, `ImproveEconomy`, income/upkeep, modifiers, `victoryPercent` | A complete, winnable game |
| **3. War and diplomacy** | Relations matrix, `DeclareWar`, treaties, conquest, elimination | Player interaction |
| **4. Fog of war** | Visibility, allied vision, per-player views | Security story (server is the only one with full state) |
| **5. Polish** | Web PubSub push, diplomatic chat, reconnection, replay viewer, up to 6 players | Presentation wow factor |

---

## 11. Open questions

Decided:
- **Win condition:** first empire to reach the host-configured `victoryPercent` of liveable tiles (§4.3).
- **Terrain costs:** base costs chosen at start and fixed; bonuses applied as derived modifiers (§4.1).
- **Interaction:** war and diplomacy (§4.2), with alliances as groups.
- **Capital loss:** the capital moves to the next biggest city. An empire is eliminated only when the weights of its captured cities reach the capture threshold (§4.2). Exact weights and threshold are decided during implementation.
- **Alliance victory:** allies win together on their combined share, capped by `maxAllianceSize` (§4.3).
- **No trade:** diplomacy is limited to peace, war and alliances.

To be decided during implementation:
1. City capture weights and capture threshold (see §4.2).
2. Default turn deadline for the presentation demo.

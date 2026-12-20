# Rust Engine Implementation Plan

Status: **in progress**. This is the step-by-step plan for turning the single-player WASM simulator in [rust_simulator/](rust_simulator/) into the deterministic multiplayer engine described in [MULTYPLAYER.md](MULTYPLAYER.md). Each step leaves the project building and the frontend working.

---

## Goals

1. **One rulebook.** The same Rust code resolves turns on the server and previews and replays them in the browser.
2. **Deterministic.** The same state and orders always give the same result, on any machine and in any build.
3. **Never crashes on player input.** Bad orders are rejected with a reason; they never panic.
4. **Testable without a browser.** All game rules run under plain `cargo test`.

---

## Target layout

```
rust_simulator/                 Cargo workspace
├── Cargo.toml                  [workspace] members
├── rust-toolchain.toml         nightly (needed only by the threaded browser build)
├── .cargo/config.toml          wasm32-only flags
├── scripts/build-wasm.sh       builds the browser package into rust_simulator/pkg
├── engine-core/                crate `engine_core`: pure game rules
│   └── src/
│       ├── lib.rs
│       ├── terrain.rs          Terrain enum
│       ├── resource.rs         Resource enum
│       ├── map.rs              terrain + resources grid, parsing, export
│       ├── cost.rs             CostTable, step_cost (the only cost formula)
│       ├── pathfinding.rs      distance map, territory claiming, growth
│       ├── world.rs            sandbox World (today's single-player model)
│       ├── error.rs            EngineError
│       ├── state.rs            GameState (step 4)
│       ├── orders.rs           Order, validation (step 5)
│       ├── turn.rs             apply_turn and phases (step 5)
│       └── view.rs             View, Diff, hashes (step 6)
├── engine-wasm/                crate `rust_simulator`: browser bindings
│   └── src/lib.rs              JS API, pixel buffers, parallel rendering, editor brushes
├── engine-node/                crate for the server build (step 7)
└── pkg/                        generated browser package (consumed by the frontend)
```

**Rules for `engine-core`**
- No `wasm-bindgen`, `web-sys`, `rayon` or logging.
- Integer maths only. Floats are allowed only in rendering code in `engine-wasm`.
- No iteration over `HashMap`/`HashSet`; use `Vec` or `BTreeMap`.
- Public functions that take player input return `Result<_, EngineError>`.
- The browser crate keeps the package name `rust_simulator`, so the frontend import paths don't change.

---

## Step 1: workspace split (no behaviour change) ✅ done

> Verified: 15 native tests pass; the JS API is unchanged (only a doc comment added); the frontend builds; and running the old and new engines side by side on all 8 maps gives pixel-identical ownership, growth, distance-map and terrain output. No compiler warnings on native or wasm32.

**Tasks**
- Turn `rust_simulator/` into a Cargo workspace with `engine-core` and `engine-wasm`.
- Move terrain, resources, map parsing/export, territory claiming, distance map and `auto_grow` into `engine-core` with identical logic. Remove `console_log!`.
- `engine-wasm` wraps `engine_core::World` and keeps **exactly** the current JS API (`World.new`, `add_empire`, `auto_grow`, `djisktra_dist_point`, render functions, buffer pointers, brushes, exports). Pixel buffers, rayon rendering and brushes live here.
- `.cargo/config.toml`: thread flags and `build-std` apply to the wasm32 browser build only.
- Add `scripts/build-wasm.sh` and an `npm run wasm` script in the frontend.
- Clean warnings (deprecated `u32::MAX`, unused deps/imports, naming).

**Done when**
- `cargo test -p engine-core` passes natively.
- The generated `pkg/rust_simulator.d.ts` exposes the same API as before the split.
- The frontend builds (`npm run build`) without changes to its code.

## Step 2: one cost formula, deterministic ordering ✅ done

> Verified: 24 native tests pass (every terrain pair, neighbour order, heap pop order, equal-cost contest in both placement orders, unknown tiles blocking). Old and new engines still give pixel-identical output on all 8 maps (none contain unknown tiles). JS API unchanged; frontend builds; no warnings.

**Tasks**
- `cost.rs`: `CostTable` (8 entries indexed by `Terrain`) and `step_cost(from, to, &CostTable) -> Option<u32>`.
  - `Unknown` is impassable (`None`).
  - Water/land transition penalty `= cost[Water] × 3` lives only here.
  - Overflow-safe additions.
- A shared 4-neighbour iterator on the map.
- Replace the four copies in `calc_territory`, `distance_map` and `auto_grow` with `step_cost`.
- Explicit tie-breaks:
  - `State` orders by cost, then tile index.
  - `AutoGrowState` orders by sort cost, true cost, tile index, then empire (initiative order arrives in step 5).
  - `Eq` and `Ord` agree.
- `empires` and `grow_counts` become `BTreeMap`.

**Done when**
- Unit tests cover `step_cost` for every terrain pair.
- Hand-made maps of a few tiles check distances and growth.
- A test shows that two empires at equal cost resolve to a fixed winner.

## Step 3: fix existing bugs (each with a regression test) ✅ done

| Bug | Fix |
|---|---|
| `import_resource_data` appends instead of replacing | Replaces in place; errors on a size mismatch and leaves resources unchanged |
| `string_to_vec` returns a vector of the wrong size on mismatch | Replaced by a strict grid parser: a resource map of the wrong size is a `DimensionMismatch` error |
| `add_empire` claims a tile before checking it is land; unchecked bounds | Validates settings, bounds, terrain and ownership first; nothing changes on error |
| `calc_territory` takes tiles from other empires | Now `claim_territory`: claims only neutral tiles; other empires' tiles are neither claimed nor crossed. A capital on another empire's tile is rejected (`TileOwned`) |
| Unknown-tile cost differs (999 / 9999 / 99999) | Impassable everywhere through `step_cost` (done in step 2) |
| `World::new` accepts ragged or empty map files | `EngineError::InvalidMap` with the offending row |
| `panic!`/`expect`/`unwrap` on input | `Result` with `EngineError` |

**JS behaviour.** The TypeScript signatures are unchanged:
- `World.new`, `import_resource_data` and `set_empire_settings` **throw** an `Error` with a readable message. The frontend already calls the first two inside `try/catch`.
- `add_empire` returns `false` on any invalid input.
- `djisktra_dist_point` clears the preview if the start is outside the map.

> Verified: 37 native tests pass. All 8 bundled maps parse under the strict rules. Old vs new comparison: 7 maps pixel-identical; on `south_america` the old engine let a capital be placed inside another empire's territory and take 1,013 of its tiles, which the new engine correctly rejects. Frontend builds; no warnings.

## Step 4: `GameState` and serialization ✅ done

Implemented in [state.rs](rust_simulator/engine-core/src/state.rs) and [modifier.rs](rust_simulator/engine-core/src/modifier.rs).

```rust
pub struct GameState {
    map: Map,                            // terrain + resources, fixed during a game
    owners: Vec<u8>,                     // per tile: 0 = neutral, else seat + 1
    dist: Vec<u32>,                      // per tile: path cost; u32::MAX = unowned
    empires: Vec<Empire>,                // indexed by seat (max 8 players)
    cities: Vec<City>,                   // id, tile, owner, level
    next_city_id: CityId,
    pairs: Vec<PairState>,               // seats × seats, symmetric: at_war, truce_until
    alliances: Vec<Option<AllianceId>>,  // indexed by seat
    settings: GameSettings,
    turn: u32,
    seed: u64,
}

pub struct Empire {
    seat, color,
    base_costs: CostTable,               // fixed at start
    modifiers: Vec<Modifier>,            // source, terrain, add_flat, add_pct, expires_turn
    effective_costs: CostTable,          // derived; not serialized, rebuilt on load
    treasury, capital_city, captured_total, eliminated,
}
```

**Decisions made while implementing**
- **Relations aren't stored as a matrix of Peace/War/Alliance.** The alliance relation is *derived* from alliance membership, and `pairs` only stores war and truce state for empires outside a shared alliance. This makes it impossible for the matrix and the alliance groups to disagree.
- **`GameSettings` holds only rule values** (victory %, fog, allied vision, reveal modifiers, truce turns, proposal expiry, max alliance size, capture threshold, starting treasury). Lobby values (turn duration, max players) stay on the server.
- **Format version byte.** `to_bytes()` = `STATE_FORMAT_VERSION` + postcard encoding. `from_bytes` rejects other versions, corrupt input, and states that break any invariant (sizes, owner seats, symmetric pairs, capitals, city ids), so turn logic can trust a loaded state.
- **Effective cost formula** uses `i128` intermediates so no input can overflow, with a 10% floor and a minimum cost of 1.
- Cities don't have a capture weight yet; it's added in phase 3 when the capture rules are decided.

**Snapshot size** (fresh 6-player game, measured): world map 2 MB raw / **20 KB gzipped**; save + hash + load ≈ 8 ms. Most of the raw size is the "unowned" distance marker, so **the server should store snapshots gzipped**. If raw size ever matters, storing `dist` only for owned tiles is an easy layout change.

> Verified: 55 native tests pass in debug and release, including round-trip (bytes and hash identical), hash changes on any change, a **golden hash** that detects accidental layout or rule changes, rejection of bad and inconsistent input, and the effective-cost formula (design-doc example, order independence, floors, expiry, overflow). No warnings.

## Single-player track (current focus)

Single-player runs entirely in the browser: the WASM build calls the same `apply_turn` the server will run later, so nothing here is thrown away when multiplayer starts.

| Step | Work | Status |
|---|---|---|
| 5a | Orders, `apply_turn`, economy, cities, victory | ✅ done (not committed yet) |
| 5c | WASM `Game` API for the frontend | in progress |
| 5d | Frontend game screen: setup, place capital, queue orders, Play Turn, HUD, victory | in progress |
| 5b | Computer opponents (bots) | **later**, once the game logic is nearly complete |
| — | Balance pass on the rule numbers | later (see measurements below) |

### Step 5a: orders and `apply_turn` ✅

**Where the rules live** (so later rule changes stay local):
- [`rules.rs`](rust_simulator/engine-core/src/rules.rs) holds **every gold and city decision**: `income` (from an `EconomySnapshot` gathered in one pass), `expansion_price`, `city_build_cost`, `can_place_capital`. The numbers are in `Rules`, stored in `GameSettings`, so each game keeps the numbers it started with. Changing a rule means editing one function; a rule that needs new inputs adds a field to `EconomySnapshot`.
- [`order.rs`](rust_simulator/engine-core/src/order.rs): `Order` (`PlaceCapital`, `SetBorder { tiles, stance }`, `Expand { budget }`, `BuildCity`), `Rejection`, `OrderEffect`, `OrderReport`, `Event`.
- [`turn.rs`](rust_simulator/engine-core/src/turn.rs): `apply_turn(&GameState, &[(Seat, Vec<Order>)]) -> TurnOutcome { state, reports, events }`. It sequences phases and never prices anything itself.
- [`expansion.rs`](rust_simulator/engine-core/src/expansion.rs): simultaneous expansion.

**Phases:** Validate → Capitals → Economy (income) → Build (cities) → Expansion → Victory. Diplomacy, modifiers, upkeep and elimination slot in later.

**Decisions made while implementing**
- **Expansion is a race measured in gold spent.** Every `Expand` order is an agent; the agent that has spent the least acts next (ties: initiative `(seat + turn) % players`, then submission order). A contested tile goes to whoever reaches it more cheaply, not whoever is processed first.
- **Border parts and Expand (current model):** each turn the player marks parts of their border with `SetBorder { tiles, stance }` (Attack / Hold; Defend was removed). A *border tile* is an owned tile touching a tile the empire doesn't own (neutral land, another empire, or water). In the browser a part is drawn by dragging from one border point to another; the engine's `border::border_segment` snaps both ends to the border (within 3 tiles) and returns the shortest path along border tiles (8-connected, the shorter way round). The engine re-checks every tile is border when resolving. `Expand { budget }` (at most one per turn) grows **only from the Attack parts**, cheapest first by path cost, until the budget is spent or nothing more can be claimed; it may spread in any direction. Hold tiles are costlier for enemies to capture (see diplomacy below). Parts last one turn. (Replaced targeted `Expand { target, budget }`, its direction discount and exponential retreat penalty; that version is kept in the git ref `refs/snapshots/pre-border-rework`.)
- **Water is crossed, never claimed;** the crossing cost is paid on the next land tile. Only neutral tiles are claimed until war exists.
- **Budgets are capped by the treasury** after city building, in submission order; only gold actually spent is deducted.
- **A new capital claims a free start area:** by default every tile within `capital_claim_budget` path cost (a radius, not a gold budget). Each empire can instead choose a **starting size in tiles** (`PlayerSetup::start_tiles`, stored on the empire; set per empire on the setup screen, default 200): that many tiles, capital included, claimed cheapest first from the capital (`Limit::Tiles`).
- **Bots** ([`bot.rs`](rust_simulator/engine-core/src/bot.rs)): every empire the player doesn't control is a bot. `bot::plan_orders(state, seat)` returns ordinary `Order`s (so resolution doesn't care who controls a seat) and sees the whole map. One "Balanced" bot for now, making reasonable **randomised** choices rather than optimal ones: a capital on a sampled free tile with neutral land around it; sometimes (35%) a city on a low-control tile if it keeps 2× the city cost; 1–3 random Attack stretches of border that touch neutral land, and Expand with 50–100% of the remaining gold. Randomness is seeded from the game seed, turn and seat, so games are repeatable. In the browser, `Game.play_turn_with_bots` fills in every seat the caller didn't send. Tests check bots only send valid orders, place capitals, grow, build cities, and are repeatable per seed.
- **Empires vs players:** `MAX_EMPIRES` (255) limits how many empires (seats) a game has, because each tile's owner is one byte. `MAX_PLAYERS` (8) is the limit on *human* players for multiplayer; it doesn't cap empires and isn't enforced yet (the lobby will use it).
- **Cities can be built on any liveable tile of your territory** without a city (no distance rule). The capital counts as a city for income.
- **Zone of control** ([`control.rs`](rust_simulator/engine-core/src/control.rs), formulas in `rules.rs`): every owned tile has control 0–100. The capital gives 100 on its tile, falling linearly to 0 at `capital_control_range` (60 tiles). Each other city adds `city_control × level` (50) falling to 0 at `city_control_range` (20 tiles). Contributions add up, capped at 100, with a floor of `min_control` (10) on any owned tile; neutral tiles are 0. Distance is straight-line in tiles, so control doesn't depend on the terrain sliders. Control is **derived** (not saved): rebuilt on load and twice per turn (before income, and at the end).
- **Per-tile income is scaled by control:** land income and resource income use `Σ control / 100` instead of a plain tile count; base and city income aren't scaled. Distant land pays less until a city is built near it.
- **Army** (formulas in `rules.rs`): each empire has an `army` count next to its treasury. Every turn, in the economy phase, it raises `army_income`: a base amount (10), plus 0.5 per land tile **scaled by control** like gold, plus 10 per city level. Army is capped by territory with `army_cap` (100 + 2 per land tile + 50 per city level; based on tile count, not control); army above the cap is lost and reported in the `Income` event as `army_lost`. Claiming a tile costs **army as well as gold**: `expansion_army_price` = 10% of the path cost, rounded up (a plain tile at cost 15 takes 2). `Expand` stops when the gold budget or the army runs out, or nothing is left to claim, and always uses as much army as it needs (no separate army budget). Expanding with 0 army is rejected (`NoArmy`). A new capital's start claim stays free. Starting army: 50.
- **Capturing (war phase, not built yet):** the cost to take a tile will scale down with the defender's control on it, so frontier and remote land is easier to take than the core.
- **Victory:** alliance (or lone empire) land share ≥ `victory_percent` of liveable tiles; tied top groups all win; finished games reject further turns.
- Rule defaults: base income 50, 1.5 gold per land tile, 10% of resource values, 25 per city level, city 200 gold, expansion gold = path cost, start radius 150, starting treasury 100, starting army 50, control 100/60 tiles (capital), 50/20 tiles per city level, minimum 10. `STATE_FORMAT_VERSION` is now 9.

**Measured** (4 players spending everything each turn): a turn takes **~1 ms** on the 720×360 world map. **Pace is too slow with the defaults:** about 8% territory growth per turn, so after 35 turns each empire holds 1–2% of the world map. Also, without war, 4 empires fill the map and stall below a 40% victory share. Both are balance items for later.

> Verified: 85 native tests pass in debug and release, including capitals, income, treasury caps, direction, water crossing, contested tiles with rotating initiative, cost-based priority, the 3:1 direction ratio, shape unchanged when costs are scaled, even growth with no pull, control falloff, city zones (own tiles only, capped), control-scaled income, control rebuilt after load and each turn, cities, victory (solo and alliance), bad input, a scripted 3-player game pinned by a **golden hash**, and a check that the order seats are submitted in doesn't change the result.

- **Diplomacy and capture (`diplomacy.rs`, `expansion.rs`, `turn.rs`):**
  - Orders: `DeclareWar`, `ProposeAlliance`, `ProposePeace`, `RespondProposal { proposal, accept }`. Declarations and accepted proposals are stored as `PendingChange`s and take effect at the start of the next turn. A proposal can be answered from the turn after it was made and expires after `proposal_expiry_turns`. Peace starts a truce (`truce_turns`) during which war can't be declared. Alliances are groups capped by `max_alliance_size`.
  - At war, Attack expansion may enter the enemy's land. A captured tile costs the neutral price × `capture_base_pct + control × capture_control_pct / 100` %, doubled again by `hold_defense_pct` when the defender holds that tile. Defaults: 150% at control 0, 300% at full control, 600% held.
  - Capturing a city's tile takes the city. When an empire's capital is taken, the capital moves to its biggest remaining city; with no city left the empire is eliminated, its land turns neutral and its diplomacy is cleared. The last group standing wins.
  - Bots reject every alliance, accept peace with a chance that grows with the war's length, sometimes offer peace in long wars, and declare war on a random neighbour with a 2% chance per turn (`bot.rs` tuning).
  - WASM: `diplomacy_json(seat)`; captured tiles animate with the claims. Save format version 10.

## Step 6: views, diffs and hashes (multiplayer)

- `view_for(&GameState, &[Event], seat) -> (View, Diff)`. With fog off, the whole map is visible.
- `apply_diff(&mut View, &Diff)` on the client.
- `view_hash(&View) -> u64`.
- **Done when** a test proves `apply_diff(view_n, diff_n) == view_for(state_n+1)` for every seat over a scripted game.

## Step 7: server build and cross-target check (multiplayer)

- `engine-node` crate: thin `wasm-bindgen` bindings for Node (`wasm-pack build --target nodejs`), single-threaded, no thread flags. It exposes `apply_turn(stateBytes, ordersJson) -> { stateBytes, diffs, hash }`.
- **Cross-target test:** the golden scenarios produce the same `state_hash` natively and in the Node WASM build.

---

## After the MVP (follows MULTYPLAYER.md delivery phases)

| Phase | Engine work |
|---|---|
| 2. Economy and victory | Income/upkeep phases, `BuildCity`, `ImproveEconomy`, modifiers, `victoryPercent` with alliance shares |
| 3. War and diplomacy | Relations matrix, treaties, `DeclareWar`, conquest with defence multiplier **scaled by the defender's zone of control** (cheaper where control is low), capital relocation, capture weights |
| 4. Fog of war | Visibility, allied vision, fog-aware views |

---

## Commands

```bash
# native tests (rules only)
cd rust_simulator && cargo test -p engine-core

# browser package → rust_simulator/pkg (used by the frontend)
cd rust_simulator && ./scripts/build-wasm.sh
# or from the frontend
cd Map_Simulator_Optimized && npm run wasm
```

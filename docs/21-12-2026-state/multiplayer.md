# Multiplayer

Multiplayer is **not playable yet**. This document separates what already exists and was built with multiplayer in mind from what is still to be built. The full design is in [MULTYPLAYER.md](../../MULTYPLAYER.md), and the cloud requirements are in the repository [README.md](../../README.md).

## The planned model

- Turn-based with **simultaneous turns**: every player queues orders and presses Play turn; the turn resolves when everyone has submitted or a deadline passes.
- The **server is the only source of truth**. It collects orders, runs the same Rust engine to resolve the turn, stores the result, and sends each player what their empire may see.
- Browsers run the same engine to preview orders, animate turns and draw the map.
- Everything is hosted on **Azure**, paid from a student credit, so the cost must stay minimal.

## What already exists

These parts of the single-player game are the foundation multiplayer will use as they are.

| Already built | Why it matters for multiplayer |
|---|---|
| `engine-core` is pure Rust, with no browser code | The same rules can run in an Azure Function |
| Deterministic `apply_turn(state, orders)` | Server and browsers get identical results from the same state and orders |
| Simultaneous turn resolution, with rotating initiative and cheapest-wins contested tiles | Order of arrival doesn't matter; nobody gains by submitting first |
| Players and bots send the same `Order` values | Bots can fill empty seats or play for absent players |
| Orders are validated and rejected with a reason, never a crash | The server can trust the engine with any player input |
| Versioned binary saves (`to_bytes` / `from_bytes`) and `state_hash` | Snapshots can be stored per turn; clients can check they are in sync |
| Golden-hash tests | Catch rule changes that would make clients and server disagree |
| Diplomacy with next-turn timing, public relations, private proposals, alliance groups and `max_alliance_size` | Already matches the multiplayer design |
| `MAX_PLAYERS = 8` (human players), separate from `MAX_EMPIRES = 255` | The lobby limit is defined; it isn't enforced yet |
| Unused game settings `fog_of_war`, `allied_vision`, `reveal_modifiers` | Placeholders for hidden information |

## What is still to be built

**Engine**
- Per-player **views**: what an empire may see (fog of war, allied vision).
- Per-turn **diffs** of changed tiles and a **view hash**, so a turn sends a few KB instead of the whole map, and clients can detect and repair a mismatch.
- A single-threaded server build of the engine, and a test that it gives the same hash as the browser build.
- Pinning the engine version per game.
- Rules left open in the design: city capture weights and the capture threshold, and the bonuses (modifiers) that change an empire's terrain costs during a game.

**Server and cloud (Azure)**
- **Entra ID** sign-in.
- An **API on App Service**: lobby and joining, submitting orders, game status, save and load.
- A **Service Bus** queue and an **Azure Function** that resolves turns with the engine.
- **Azure SQL** for users, games, players and turn status; **Blob Storage** for turn snapshots (gzipped).
- **Static Web Apps** hosting the frontend, with the COOP/COEP headers the threaded WASM build needs.
- Networking and security: VNet, NSG, Private Endpoints and Private DNS, Managed Identity, Key Vault.
- Monitoring with Application Insights and Azure Monitor, and a budget alert in Cost Management.
- Infrastructure as code with one-command teardown, and GitHub Actions for deploy and destroy.

**Game flow**
- Lobby, game settings locked at start, turn deadline timer.
- Protection against resolving a turn twice.
- Polling for turn status first, push notifications (Web PubSub) later.
- Reconnecting: load the latest view, then continue with diffs. Missed turns count as passes.
- Replays from the stored snapshots. Chat is a stretch goal.

**Decisions still open**
- API language (Node/TypeScript suggested) and Terraform or Bicep.
- The demo's turn deadline.
- City capture weights and the capture threshold.

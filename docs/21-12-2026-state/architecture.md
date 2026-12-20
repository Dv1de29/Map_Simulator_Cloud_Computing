# Architecture

The game runs entirely in the browser. The rules are a deterministic Rust engine compiled to WebAssembly (WASM); a React frontend draws the map and collects orders.

```
┌──────────────── Browser ─────────────────────────────────────────┐
│  React frontend (Map_Simulator_Optimized)                         │
│    setup screen · game screen · map layers · diplomacy UI         │
│                 │ orders (JSON)            ▲ reports, views (JSON) │
│                 ▼                          │ pixel buffers         │
│  engine-wasm  (WASM bindings, rendering into pixel buffers)        │
│                 │                                                  │
│  engine-core  (pure game rules: state, turns, bots)                │
└───────────────────────────────────────────────────────────────────┘
```

## 1. Repository layout

| Path | Contents |
|---|---|
| `rust_simulator/` | Rust workspace |
| `rust_simulator/engine-core/` | The game rules, plain Rust with no browser code |
| `rust_simulator/engine-wasm/` | Browser bindings (package name `rust_simulator`) |
| `rust_simulator/scripts/build-wasm.sh` | Builds the browser package into `rust_simulator/pkg/` (not committed) |
| `Map_Simulator_Optimized/` | React 19 + Vite frontend |
| `Map_Simulator_Optimized/public/resources/maps/` | The 8 built-in maps (text files, one character per tile) |
| `MULTYPLAYER.md`, `RUST_IMPLEMENTATION.md` | Design document and engine implementation plan |

## 2. engine-core: the rules

Pure, deterministic Rust. It has no threads, logging or browser APIs, so the same code can later run on a server.

| Module | Responsibility |
|---|---|
| `terrain.rs`, `resource.rs`, `map.rs` | Terrain and resource types; map parsing (rows must be equal length) and neighbours |
| `cost.rs` | `step_cost`: the only definition of movement cost |
| `pathfinding.rs` | Distance maps (Dijkstra) |
| `state.rs` | `GameState`: map, owners, empires, cities, relations, alliances, proposals, pending changes, settings, turn, seed, winners. Save/load and state hash |
| `order.rs` | Orders, rejections, per-order effects and turn events |
| `rules.rs` | Every economy, control, expansion and capture formula, and the `Rules` numbers |
| `turn.rs` | `apply_turn(state, orders) → new state + reports + events`, phase by phase |
| `expansion.rs` | Simultaneous multi-source expansion (claims, captures, starting areas) |
| `border.rs` | Border tiles, border parts between two points, all empires' borders |
| `control.rs` | Zone of control per tile, and median control per grid cell |
| `diplomacy.rs` | War, peace, alliances, proposals, truces, elimination clean-up |
| `bot.rs` | `plan_orders(state, seat)`: bot orders for one empire |
| `world.rs` | The older sandbox world used by the Map tab |

**One turn function.** Everything a turn does goes through `apply_turn`. Players and bots send the same `Order` values, and the result is a new state plus one report per order and a chronological list of events. Seats that send nothing pass.

**Determinism.** The same state and orders always give the same result, on any machine:
- integer maths only (straight-line distances use an integer square root);
- ordered maps (`BTreeMap`) instead of hash maps;
- a fixed neighbour order and fixed tie-breaks (initiative rotates by turn);
- bot randomness comes from a small seeded generator (SplitMix64) using the game seed, the turn and the seat;
- the result doesn't depend on the order in which seats' orders arrive.

**No panics on input.** Bad input (a malformed map, an invalid order, a corrupt save) produces an `EngineError` or an order rejection with a reason, never a crash.

**Derived data isn't saved.** Zone of control is recomputed from ownership and cities after loading and during each turn, so it can't disagree with the state.

## 3. Saves and the state hash

- `GameState::to_bytes()` writes a version byte followed by the state in the compact binary format *postcard*. The same state always gives the same bytes. The format version is currently **10**.
- `GameState::from_bytes()` rejects corrupt data, a different format version, and inconsistent states (for example an owner seat that doesn't exist, a one-sided war, or a capital that isn't one of the empire's cities).
- `state_hash()` is an xxh3 hash of the saved bytes. **Golden-hash tests** pin the hash of a fixed state and of a scripted game, so any accidental change to the rules or the format makes a test fail.
- The frontend's save file (`.mapsim.json`) wraps the saved bytes together with the empire names and the seat you play.

## 4. engine-wasm: the browser bindings

A thin layer over `engine-core`, exported with `wasm-bindgen` as the class `Game`. Data crosses as JSON strings; images cross as pointers into WASM memory, which the frontend copies onto canvases.

| Group | Functions |
|---|---|
| Lifecycle | `new(map_text, resource_text?, setup_json)`, `load(bytes)`, `save()`, `state_hash()` |
| Turns | `play_turn(orders)`, `play_turn_with_bots(orders)` (bots fill every seat not sent), `bot_orders(seat)`, `claims()` (tiles taken last turn, for the animation) |
| Preview | `preview(seat, orders)`, `preview_claims()` |
| Reading state | `width`, `height`, `turn`, `is_over`, `winners`, `rules_json`, `empires_json`, `cities_json`, `tile_json`, `diplomacy_json(seat)` |
| Borders and control | `border_segment(seat, a, b)`, `border_tiles(seat)`, `all_border_tiles()`, `control_grid(cell)` |
| Rendering | `render_terrain`, `render_ownership`, `render_control`, `render_diplomacy(seat)` and their `*_ptr` buffers |

The older sandbox and map editor (Map and Editor tabs) also live in this crate.

## 5. Frontend

React 19 with Vite. The game lives in `Map_Simulator_Optimized/src/game/`.

| Path | Responsibility |
|---|---|
| `GameScreen.tsx` | Game state holder: orders, previews, turn playing, sidebar, diplomacy, saves |
| `setup/` | Setup screen (`SetupScreen.tsx`), empire drafts and game creation (`drafts.ts`), live preview, presets (`preset.ts`), random capitals (`randomEmpires.ts`) |
| `GameMap.tsx` | Puts the map together from the pieces below |
| `map/MapProvider.tsx`, `map/context.ts` | Shared map data (game, WASM memory, size, redraw counter) and the viewport (zoom, pan, screen ↔ tile conversion) |
| `map/layers/` | Layers drawn one pixel per tile, which scale with zoom: terrain, territory / control / diplomacy colours, empire borders, expansion preview, border parts |
| `map/overlays/` | Layers drawn at screen resolution, which stay sharp at any zoom: city markers, order markers, control-grid numbers, the border-drag line |
| `map/hooks/` | Window fitting, wheel zoom, pointer gestures (click, drag, pinch, border drag), claim animation, control-grid cache |
| `diplomacy/` | Right-click diplomacy menu, Diplomacy sidebar section, rules for which actions are available |
| `io/` | Save files and browser file helpers |
| `types.ts`, `describe.ts` | TypeScript mirrors of the engine's JSON, and the text shown for orders, results and events |

**Data flow of one turn**
1. The player queues orders in `GameScreen`. Every change runs `game.preview(...)`, which resolves the turn on a copy of the state and returns the reports and the tiles that would be claimed.
2. **Play turn** calls `game.play_turn_with_bots(orders)`: the engine plans bot orders and resolves the turn.
3. The frontend reads the new state through the `*_json` functions, animates `claims()`, then redraws the layers.

## 6. Tests and checks

- **110 engine tests** (`cargo test -p engine_core`), covering movement costs, map parsing, pathfinding, border parts, expansion and contested tiles, economy and army, zone of control, turn phases, saving and loading, golden hashes, diplomacy (war timing, captures, Hold, capital relocation, elimination, peace and truce, alliance size, expiry) and bots (no rejected orders, same seed gives the same game).
- `cargo check --workspace --all-targets` builds without warnings.
- The frontend passes TypeScript (`npx tsc -b`) and ESLint.
- Features were checked end to end in headless Chrome against the running app.

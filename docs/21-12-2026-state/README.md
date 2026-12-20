# Empire Simulation Map: state of the game on 21 December 2026

This folder describes how the game works **as of 21 December 2026** (commit `554a3cb` on `main`). Apart from the multiplayer document, it describes only behaviour that is implemented and can be played today.

| Document | What it covers |
|---|---|
| [gameplay.md](gameplay.md) | How a game is set up and played: the turn, orders, economy, expansion, war and diplomacy, victory, bots, and the screen and controls |
| [rules-reference.md](rules-reference.md) | Every formula and default number the engine uses |
| [architecture.md](architecture.md) | How the code is organised: the Rust engine, the WASM bindings, the React frontend, determinism, saves and tests |
| [multiplayer.md](multiplayer.md) | What already exists that multiplayer will build on, and what is still to be built |

## The game in one paragraph

Each empire is placed on a real-world map made of terrain tiles. Every turn, every empire submits orders at the same time: mark parts of its border to attack from or hold, spend gold to expand, build cities, and handle diplomacy. The turn is then resolved in one go. Gold and army come from land, scaled by how firmly the empire controls it (its **zone of control**). At war, expansion can capture enemy land and cities. An empire, or an alliance of empires, wins by holding a chosen share of the land, or by being the last one standing. You play one empire; every other empire is played by a bot. The whole game runs in the browser: the game rules are a Rust engine compiled to WebAssembly.

## Running it

From the repository root:

```bash
# 1. Build the Rust engine into the browser package (rust_simulator/pkg)
cd rust_simulator
./scripts/build-wasm.sh

# 2. Install frontend dependencies (first time, or after package.json changes)
cd ../Map_Simulator_Optimized
npm install

# 3. Start the dev server
npm run dev
```

Open the URL it prints (normally http://localhost:5173) and click **Play** in the top bar.

- `rust_simulator/pkg` is not committed. Run step 1 again after pulling or changing Rust code (or run `npm run wasm` from the frontend folder), then refresh the page.
- Requirements: `rustup` (the nightly toolchain is picked up from `rust-toolchain.toml`), `wasm-pack` (`cargo install wasm-pack`), and Node.js.
- Engine tests: `cd rust_simulator && cargo test -p engine_core` (110 tests).

## What is not in the game yet

The game is single-player in the browser. There is no server, no cloud deployment, no accounts and no online multiplayer yet. Those are covered in [multiplayer.md](multiplayer.md).

# Empire Simulation Map

A turn-based strategy game about growing an empire across real-world maps, built as a cloud computing project on Microsoft Azure.

## The game

Each empire starts from a capital on a map made of terrain tiles (plains, forests, rivers, mountains, deserts, ice and water). Every turn, all empires submit their orders at the same time, and the turn is resolved in one go:

- **Expand**: mark parts of your border as *Attack* and spend gold and army to claim land outward from them. Each empire has its own terrain costs, so the land you grow into depends on the costs you chose.
- **Economy**: land, resources and cities produce gold and army every turn, scaled by your **zone of control**. Land near your capital and cities pays in full; remote land pays little.
- **Cities**: build them anywhere in your territory to raise income and extend your control.
- **War and diplomacy**: declare war, propose alliances and make peace. At war, expansion captures enemy land; well-controlled land and borders set to *Hold* are much harder to take. Losing your capital moves it to your next city; losing every city eliminates you.
- **Victory**: an empire, or an alliance, wins by holding a chosen share of the land, or by being the last one standing.

The rules are a deterministic engine written in **Rust** and compiled to **WebAssembly**, with a **React** frontend. The same orders on the same state always give the same result, on any machine. Today the game is fully playable in the browser against bots. See [docs/21-12-2026-state](docs/21-12-2026-state/README.md) for the full description.


| Map | Diplomacy |
| -- | -- |
| <img width="1180" height="728" alt="Screenshot 2026-12-20 at 22 08 28" src="https://github.com/user-attachments/assets/e64f6f1a-71a9-4dc7-ba43-98aeeaaaa7f3" /> | <img width="1162" height="727" alt="Screenshot 2026-12-20 at 23 33 11" src="https://github.com/user-attachments/assets/db104b9d-ff1e-4fbb-92da-fe2cd9a4ac65" /> | 




## Cloud architecture (planned)

The next stage turns the game into **online multiplayer** hosted on Azure. The server is the single source of truth: it collects every player's orders, resolves the turn with the same Rust engine the browser uses, stores the result, and sends each player only what their empire is allowed to see.

```
 Browser (React + WASM engine)
    │  sign-in (Entra ID)      ▲ turn result (per-player diff)
    ▼                          │
 Static Web Apps ──► App Service API ──► Service Bus queue ──► Azure Function
                         │   ▲                                   (Rust engine as WASM)
                         ▼   │                                      │
                      Azure SQL  ◄──────────────────────────────────┤
                      Blob Storage  ◄───────────────────────────────┘
   All inside a VNet with Private Endpoints · Managed Identity · Key Vault · Application Insights
```

### What each service does

| Service | Role |
| :--- | :--- |
| **Azure Static Web Apps** (Free) | Hosts the React frontend and the WASM engine. Sends the COOP/COEP headers that the multi-threaded WASM build needs. |
| **Entra ID** | Microsoft-account sign-in. The API checks the token on every request. |
| **App Service** (B1) | The API (Node/TypeScript): lobby, joining games, submitting orders, game status, save and load. It checks that a player only sends orders for their own empire and only in an open turn. |
| **Service Bus** (Standard) | Queue of "resolve turn" jobs, so the API answers instantly and the heavy work runs in the background. Duplicate detection stops a turn from being resolved twice. |
| **Azure Functions** (Flex Consumption) | Triggered by the queue. Loads the game state, runs the Rust engine's `apply_turn` on everyone's orders, stores the new state, and builds one filtered result per player. |
| **Azure SQL** (serverless, auto-pause) | Users, games, players and seats, game settings, submitted orders, turn status, save slots. |
| **Blob Storage** | A gzipped snapshot of the full game state for every turn (for reconnecting, replays and loading saves), plus the map files. |
| **Virtual Network, NSG, Private Endpoints, Private DNS** | SQL and Blob Storage are reachable only from inside the VNet, never from the internet. The API and the Function connect through VNet integration. |
| **Managed Identity** | The API and the Function access SQL, Blob Storage and Service Bus without passwords or connection strings. |
| **Key Vault** | Holds the few remaining secrets and settings. |
| **Application Insights, Azure Monitor** | Logs, request traces, turn-resolution times and failures. |
| **Cost Management** | Budget alerts at 50% and 80% of the monthly credit. |
| **Terraform + GitHub Actions** | The whole infrastructure is code. One workflow deploys it and another destroys it, authenticating with OIDC (no stored secrets). |

### One turn, step by step

1. **Sign in and join.** The player signs in with Entra ID and opens a game from the lobby. The browser downloads the map once (cached) and the player's current view of the game.
2. **Plan.** The player queues orders: border parts, expansion, cities, diplomacy. The browser's own engine previews each order instantly. Nothing is sent yet.
3. **Commit.** **Play turn** sends the order list to the API (`POST /games/{id}/turns/{n}/orders`), which stores it in SQL. Other players see that this player is ready, but not what they ordered.
4. **Queue.** When every player has committed, or the turn deadline passes, the API puts a "resolve turn n" message on the Service Bus queue. Players who missed the deadline pass.
5. **Resolve.** The Function loads the state snapshot from Blob Storage and the orders from SQL, and runs the engine. Because the engine is deterministic, the order in which players submitted doesn't matter.
6. **Store.** The Function saves the new snapshot to Blob Storage, marks the turn done in SQL, and records a small per-player result: the tiles that changed in that player's view, their order results, and a fingerprint (hash) of their view.
7. **Notify.** The browser polls `GET /games/{id}/turns/{n}` (later: a push via Web PubSub), downloads its result of a few KB, animates the turn, and checks the fingerprint. If its map differs from the server's, it downloads the full view again.

### Security

- No database or storage account has a public endpoint. Everything goes through Private Endpoints inside the VNet.
- Services authenticate to each other with Managed Identity, so no passwords live in code or configuration.
- Each player receives only what their empire may see. Other players' orders and hidden areas of the map never leave the server.
- The server re-checks every order with the engine. A modified browser can't break the rules.

### Roadmap

1. **Done:** deterministic Rust engine, single-player game in the browser with bots, war and diplomacy.
2. **Engine for the server:** per-player views (fog of war), per-turn diffs and view fingerprints, a single-threaded build for the Function.
3. **Minimal Azure end-to-end:** Terraform for all services above; one message through Static Web Apps → API → Service Bus → Function → SQL and Blob, then torn down.
4. **Multiplayer:** lobby, turn deadline, order submission, turn resolution in the Function, polling for results, reconnecting.
5. **Production polish:** Entra sign-in in the frontend, saves in the cloud, monitoring dashboards, budget alerts, GitHub Actions deploy and destroy.

## Running the game locally

```bash
cd rust_simulator && ./scripts/build-wasm.sh     # build the engine into rust_simulator/pkg
cd ../Map_Simulator_Optimized && npm install && npm run dev
```

Open http://localhost:5173 and click **Play**. Requirements: Rust (`rustup`, nightly is picked up automatically), `wasm-pack` and Node.js.

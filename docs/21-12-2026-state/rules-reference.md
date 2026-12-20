# Rules reference

Every formula and default number the engine uses today. All game maths is integer-only (divisions round down unless stated).

Where to change them:
- Economy, control, expansion and capture numbers: `Rules` in [rules.rs](../../rust_simulator/engine-core/src/rules.rs). All gold, army and city rules live in that one file.
- Game settings (victory, starting values, diplomacy timings): `GameSettings::default_for` in [state.rs](../../rust_simulator/engine-core/src/state.rs). Victory %, starting gold and starting army can also be set on the setup screen.
- Bot behaviour: the `tuning` block in [bot.rs](../../rust_simulator/engine-core/src/bot.rs).
- Movement cost formula: `step_cost` in [cost.rs](../../rust_simulator/engine-core/src/cost.rs).

## Terrain and movement

| Terrain | Default cost | Can be owned | Watery |
|---|---|---|---|
| Water | 25 | no | yes |
| River | 10 | yes | yes |
| Plain | 15 | yes | no |
| Mountain | 80 | yes | no |
| Desert | 60 | yes | no |
| Forest | 20 | yes | no |
| Ice | 100 | yes | no |

Costs are per empire (1–100 on the setup screen) and fixed for the game.

**Step cost** of moving onto a neighbouring tile (up, down, left, right):

```
step_cost = cost[to terrain]  +  (cost[Water] × 3  if exactly one of the two tiles is watery)
```

## Game settings

| Setting | Default |
|---|---|
| Victory: share of land tiles | 40% |
| Starting gold | 100 |
| Starting army | 50 |
| Starting tiles per empire | 200 (setup screen default; engine fallback is a path-cost radius of 150) |
| Truce after peace | 5 turns |
| Proposal expiry | 3 turns |
| Maximum alliance size | half the number of empires, at least 2 |
| Maximum empires | 255 |
| Maximum orders per empire per turn | 64 |
| Expand orders per turn | 1 |
| Border part snap distance | 3 tiles |
| Maximum border part length | 4096 tiles |

## Zone of control

Distances are straight-line, in tiles.

```
capital   = 100 × (1 − distance / 60)                    (0 beyond 60 tiles)
each city = 50 × level × (1 − distance / 20)             (0 beyond 20 tiles; only its owner's tiles; not the capital)
control   = clamp(capital + sum of cities, 10, 100)      for owned tiles
control   = 0                                            for neutral tiles
```

| Rule | Default |
|---|---|
| `capital_control` / `capital_control_range` | 100 / 60 tiles |
| `city_control` (per level) / `city_control_range` | 50 / 20 tiles |
| `min_control` | 10 |

## Economy

Only empires with a capital earn anything. "Σ control" means the sum of the control values (0–100) of the owned tiles concerned.

```
gold income  = 50
             + Σ control (land tiles) × 150 / 10 000              (1.5 gold per fully controlled tile)
             + Σ (resource value × control) × 10 / 10 000          (10% of resource value, scaled by control)
             + 25 × Σ city levels

army income  = 10
             + Σ control (land tiles) × 50 / 10 000               (0.5 army per fully controlled tile)
             + 10 × Σ city levels

army cap     = 100 + 2 × land tiles + 50 × Σ city levels
```

Army above the cap is discarded when army is raised.

| Rule | Default |
|---|---|
| `base_income` | 50 |
| `tile_income_per_100` | 150 |
| `resource_income_pct` | 10 |
| `city_income` (per level) | 25 |
| `army_base_income` | 10 |
| `army_tile_income_per_100` | 50 |
| `army_city_income` (per level) | 10 |
| `army_cap_base` | 100 |
| `army_cap_per_100_tiles` | 200 |
| `army_cap_per_city_level` | 50 |
| `city_cost` | 200 gold |

Cities are built at level 1, on any owned land tile without a city.

## Expansion

For each claimed neutral tile, with `path_cost` = its step cost (plus the cost of any water crossed just before it):

```
gold = path_cost × 100 / 100                 (expansion_price_pct = 100)
army = ceil(path_cost × 10 / 100)            (expansion_army_pct = 10)
```

Example: a Plain tile at cost 15 costs 15 gold and 2 army.

Claim order: increasing total path cost from the Attack border tiles (multi-source Dijkstra). Several empires expand at once; the next tile goes to the empire that has spent the least so far, and a contested tile goes to whoever reaches it more cheaply, ties going to initiative.

**Initiative**: seat `s` has rank `(s + turn) mod number_of_empires`; lower acts first.

## Capturing (at war)

For an enemy tile with the defender's control `c` (0–100):

```
multiplier % = 150 + c × 150 / 100           (150% at control 0, 300% at control 100)
             × 2   if the defender holds the tile this turn
capture gold = ceil(neutral gold × multiplier / 100)
capture army = ceil(neutral army × multiplier / 100)
```

| Rule | Default |
|---|---|
| `capture_base_pct` | 150 |
| `capture_control_pct` | 150 |
| `hold_defense_pct` | 200 |

Example: a fully controlled, held Plain tile (neutral price 15 gold, 2 army) costs 90 gold and 12 army.

Capturing a city tile takes the city. A capital that is lost moves to the owner's highest-level remaining city (oldest first on a tie). An empire with no city left is eliminated and its land becomes neutral.

## Victory

```
land share = owned land tiles × 100 / all land tiles
```

A group (an alliance, or an empire without one) wins when its combined land share reaches the victory percentage; if several do in the same turn, the one with the most land wins. If at least one empire has been eliminated and only one group is left, it wins.

## Bot tuning

| Constant | Default | Meaning |
|---|---|---|
| `CAPITAL_SAMPLES` / `CAPITAL_CANDIDATES` | 400 / 8 | Random tiles tried for a capital / valid spots compared |
| `CAPITAL_LOOK_RADIUS` | 4 | Area checked around a capital spot |
| `CITY_CHANCE_PCT` | 35 | Chance to build a city when affordable |
| `CITY_GOLD_MULTIPLE` | 2 | Gold that must remain, in city costs |
| `CITY_SAMPLES` | 32 | Tiles sampled for a city spot (lowest control wins) |
| `MAX_PARTS` | 3 | Attack parts per turn |
| `PART_MIN_TILES` / `PART_MAX_TILES` | 6 / 40 | Tiles per Attack part |
| `EXPAND_MIN_PCT` / `EXPAND_MAX_PCT` | 50 / 100 | Share of remaining gold spent on expansion |
| `WAR_CHANCE_PCT` | 2 | Chance per turn to declare war on a neighbour |
| `PEACE_ACCEPT_BASE_PCT` / `_PER_TURN_PCT` / `_MAX_PCT` | 10 / 5 / 60 | Chance to accept peace |
| `PEACE_OFFER_AFTER_TURNS` / `PEACE_OFFER_PCT` | 5 / 3 | When and how often to offer peace |
| `HOLD_CHANCE_PCT` | 50 | Chance to hold a stretch facing an enemy |

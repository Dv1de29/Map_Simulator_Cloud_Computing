# Gameplay

How a game is set up and played today. Exact formulas and default numbers are in [rules-reference.md](rules-reference.md).

## 1. The map

- A map is a grid of tiles. Each tile has a **terrain**: Water, River, Plain, Mountain, Desert, Forest or Ice. Some tiles also carry a **resource** with a value.
- There are 8 built-in maps: Europe, World, Africa, East Asia, Middle East, South America, West Mediterranean and Scandinavia.
- **Water can never be owned.** Every other terrain is land and can be owned by one empire at a time.
- Moving between tiles costs gold. Each empire has its own **terrain costs** (one number per terrain), chosen on the setup screen and fixed for the whole game. Crossing between water (Water or River) and dry land adds an extra charge on top.

## 2. Setting up a game (Play tab)

The setup screen shows the selected map live, with every placed empire's capital and starting area.

**Empires**
- **Add empire** adds a new empire to the list. There can be up to 255 empires.
- **Add N random empires** (slider 1–25) adds that many bot empires, each with a capital on a random land tile. Capitals are spread out so that no two are close together, including capitals placed earlier.
- **Play as** chooses which empire you control. Every other empire is played by a bot.
- For the selected empire you can edit:
  - its **name** and **colour**;
  - its **capital**: click a land tile on the map (or **Clear** it);
  - its **starting tiles** (1–5000, default 200): how many tiles it owns when the game starts, taken cheapest-first around the capital using its own terrain costs;
  - its **terrain costs** (1–100 per terrain).
- A capital can't go on water or on another empire's land. Changing the map clears all capitals.
- Bot empires without a capital choose their own on the first turn. Your own empire may also start without one; you then place it in your first turn.

**Game settings**
- **Victory: % of land** (default 40).
- **Starting gold** (default 100) and **Starting army** (default 50).

**Files**
- **Export preset / Import preset**: a readable JSON file with the map, settings, which empire you play, and every empire's name, colour, starting tiles, terrain costs and capital. Importing loads it into the setup screen, where it can still be edited.
- **Load saved game** (browser slot) and **Import save** (file) open a game in progress.

**Start game** is enabled once the setup is valid. If any capital was placed during setup, the game starts at turn 1; otherwise at turn 0.

## 3. The turn

Turns are **simultaneous**. During a turn you queue orders; when you press **Play turn**, the bots plan their orders and the engine resolves everything at once. Pressing Play turn with no orders passes.

Each turn is resolved in this order:

1. **Validation.** Orders from eliminated empires, and orders beyond 64 in one turn, are rejected.
2. **Diplomacy.** Changes decided last turn take effect (wars start, peace and alliances begin). Then this turn's declarations, proposals and answers are processed; they take effect next turn.
3. **Capitals.** New capitals are placed.
4. **Borders.** Border parts (Attack / Hold) are checked.
5. **Economy.** Every empire with a capital collects gold and army. Army above the cap is lost.
6. **Cities.** Cities are built and paid for.
7. **Expansion.** Every empire's expansion, and the starting area of any new capital, runs at the same time.
8. **Captures.** An empire that lost its capital moves it to its biggest remaining city; an empire with no city left is eliminated.
9. **Victory** is checked.

Because income is collected before cities and expansion, the gold you can spend in a turn is your current gold plus this turn's income. The sidebar shows it as "Available this turn".

**Initiative.** When two empires are tied (for example both reach a tile for exactly the same gold), the one with better initiative wins. Initiative rotates every turn, so no seat is always favoured.

After the turn, the claimed and captured tiles are animated in the order they were taken, and a **Turn results** panel lists your income, each order's outcome, and diplomatic and military events involving you.

## 4. Orders

| Order | How to give it | What it does |
|---|---|---|
| Place capital | **Place capital** tool, click a land tile | Founds your capital and claims your starting area for free. Only while you have no capital. |
| Border part | **Border** tool, drag along your border | Marks a stretch of your border as **Attack** or **Hold** for this turn (see below). |
| Expand | Automatic when you have an Attack part | Spends gold and army to claim land outward from your Attack parts. One per turn. |
| Build city | **Build city** tool, click a tile in your territory | Builds a city for 200 gold. |
| Declare war / Propose alliance / Propose peace | Right-click another empire on the map | See section 7. |
| Accept / Reject proposal | Diplomacy section of the sidebar | See section 7. |

Orders are previewed as you queue them: each one shows whether it would succeed and, for expansion, how many tiles it would claim for how much gold. The order list shows the 5 most recent orders and can be expanded to show all. Any order can be removed with ✕.

Clicking the active tool's button again deselects it. With no tool selected, the map only pans, zooms and shows tile information.

## 5. Borders and expansion

**Border tiles.** A border tile is a tile you own that touches a tile you don't own: neutral land, another empire's land, or water.

**Border parts.** With the Border tool, drag from one point of your border to another. Both ends snap to your nearest border tile (within 3 tiles), and the part is the shortest path between them walking along your border. A new part starts as **Attack** and is selected. Clicking a part selects it; the **Attack / Hold** buttons under the map set its stance. A tile belongs to one part only: a new part takes overlapping tiles away from older ones. Parts last one turn and are cleared afterwards.

- **Attack**: expansion grows only from Attack parts.
- **Hold**: enemies pay twice as much to capture those tiles this turn.

**Expansion.** If you have at least one Attack part, an Expand order is added automatically. Its budget is the **Expansion gold cap** slider, capped by the gold left after cities.

Expansion works like a Dijkstra search started from every Attack tile at once:
- Tiles are claimed in order of their total path cost from your Attack parts, cheapest first.
- **Each claimed tile costs only its own step** (the terrain cost of moving onto it, plus the water/land crossing charge), not the whole path. Water is crossed but never claimed: the cost of the crossing is paid on the first land tile on the far side.
- Each tile also costs **army**: 10% of its gold price, rounded up.
- Expansion stops when the gold budget or the army runs out, or when nothing more can be claimed. A tile that can't be afforded is skipped, and a cheaper one further away can still be taken.
- It only enters neutral land, except land of empires you are **at war** with (section 7).
- It can spread in any direction from the Attack parts.

**Simultaneous expansion.** All empires expand at the same time. A contested tile goes to whoever reaches it more cheaply; ties go to initiative.

**The starting area** of a new capital is claimed the same way, from the capital, for free: exactly the empire's starting tiles, or a path-cost radius of 150 if none was set.

## 6. Economy

**Gold** is earned every turn by empires with a capital:
- a base amount (50),
- plus 1.5 gold per land tile, scaled by that tile's control,
- plus 10% of each owned resource's value, scaled by control,
- plus 25 per city level.

**Army** is raised every turn:
- a base amount (10),
- plus 0.5 per land tile, scaled by control,
- plus 10 per city level.

**Army cap**: 100, plus 2 per land tile, plus 50 per city level. Army above the cap is lost when the turn's army is raised; the turn results say how much.

Gold and army are spent on expansion (and gold on cities).

**Cities** cost 200 gold and can be built on any land tile you own that has no city. Each city adds income and army every turn and extends your zone of control. Your capital is also a city.

## 7. Zone of control

Every owned tile has a **control** value from 0 to 100, showing how firmly its owner holds it.

- The **capital** gives 100 on its own tile, falling evenly to 0 at 60 tiles away (straight-line distance, not path cost).
- Every **other city** adds its own zone: 50 per city level on its tile, falling to 0 at 20 tiles. It only applies to its owner's tiles.
- Contributions add up and are capped at 100. Every owned tile has at least 10.
- Neutral tiles have 0.

Control matters in two ways:
- **Income**: the per-tile part of gold and army is scaled by control, so distant land earns little until a city is built near it.
- **Defence**: enemy captures cost more where control is high (section 8).

## 8. War and diplomacy

**Relations.** Every pair of empires is at **Peace** (the default), at **War**, or in the same **Alliance**. Relations are public.

**Right-click** another empire's tile to open the diplomacy menu. It shows your current relation and the possible actions:
- at peace: **Declare war**, **Propose alliance**;
- at war: **Propose peace**;
- allied: no actions.

Unavailable actions are greyed out with the reason. Choosing an action queues it; choosing it again cancels it. The menu closes on a click elsewhere or Escape.

**Timing.**
- A war declaration takes effect at the start of the **next** turn. Fighting can't start in the turn war is declared.
- A proposal can be answered from the turn after it was made, and expires after 3 turns without an answer.
- An accepted proposal takes effect at the start of the turn after it is accepted.
- **Peace** starts a **truce** of 5 turns during which neither side can declare war on the other.
- Declaring war cancels open proposals between the two empires.

**Alliances** are groups: an empire is in at most one alliance, and every member is allied with every other. An alliance can't grow beyond the maximum size (half the number of empires, at least 2). Allies can't declare war on each other.

**The Diplomacy section** of the sidebar lists proposals sent to you, with **Accept** and **Reject** buttons, and every empire you're at war or allied with (or in a truce with).

**Capturing land.** At war, Attack expansion can enter the enemy's land. A captured tile costs more than a neutral one, in both gold and army:
- ×1.5 at control 0, rising to ×3 at full control (100);
- doubled again if the defender marked the tile **Hold** this turn, so up to ×6.

**Cities and capitals.** Capturing a tile with a city takes the city. If it was the empire's **capital**, its capital moves at the end of the turn to its biggest remaining city (highest level, then the oldest). An empire with no city left is **eliminated**: its remaining land becomes neutral and it leaves all wars, alliances and proposals.

## 9. Victory

At the end of every turn:
- An alliance, or an empire without one, wins when its members together hold at least the **victory percentage** of all land tiles. All its members win. If several cross the line in the same turn, the one with the most land wins.
- If any empire has been eliminated and only one empire or alliance is left, it wins whatever its share.

The game then shows a Victory or Defeat banner.

## 10. Bots

Every empire you don't play is a bot. A bot sees the whole map and sends the same kind of orders a player does. Its choices are randomised from the game's seed, the turn and the empire, so replaying the same game gives the same bot moves.

Each turn a bot:
1. **Places a capital** if it has none: it samples random free land tiles and picks the one with the most land around it (within 4 tiles), avoiding spots next to other empires.
2. **Handles diplomacy:**
   - rejects every alliance proposal;
   - accepts peace with a chance of 10%, plus 5% per turn of war, up to 60%;
   - after 5 turns of war, offers peace with a 3% chance per turn;
   - declares war on a random neighbour it's at peace with (outside a truce) with a 2% chance per turn.
3. **Builds a city** with a 35% chance, if it can pay and still keep twice the city cost. It picks a low-control tile in its territory.
4. **Marks border parts**: at war, it holds a stretch facing the enemy with a 50% chance. It marks 1 to 3 random Attack parts (6 to 40 tiles each) on border that touches neutral or enemy land.
5. **Expands** with a random 50–100% of the gold it has left.

Bots are meant to act sensibly and visibly, not to play well.

## 11. The game screen

**Sidebar**
- **HUD**: turn, gold, income, army (current / cap), army per turn, land share against the victory percentage (with a progress bar), tiles, cities and average control.
- **Orders**: tool buttons (Place capital, Border, Build city), a hint for the active tool, the Expansion gold cap slider, the gold and army available this turn, the order list with previews, and **Play turn**.
- **Diplomacy**: proposals to answer, and current wars, alliances and truces.
- **Turn results** for the last turn.
- **Tile information** for the tile under the cursor: terrain, resource, owner, city and control.
- **Save / Load** (browser slot), **New game** (back to setup, keeping your empires), **Export save / Import save** (files).

**Map views** (buttons above the map)
- **Territory**: each empire in its colour.
- **Control**: owned tiles coloured from red (low control) through yellow to green (full), with a grid of numbers showing the median control of the owned tiles in each cell. The grid gets finer as you zoom in, down to one number per tile.
- **Diplomacy**: relations as seen by one selected empire: the selected empire in blue, its allies green, empires at war with it red, the rest grey. It starts on your empire; left-click an empire to select it, or neutral land to go back to yours. In this view, left-clicks only select.

Every empire always has a black border line around its territory. Cities are drawn as squares and capitals as stars.

**Controls**
- **Zoom**: mouse wheel or trackpad pinch (towards the cursor), two-finger pinch on touch screens, or the +, − and ⤢ (fit) buttons.
- **Pan**: drag the map.
- **Left-click**: use the active tool (or select an empire in the Diplomacy view).
- **Right-click**: diplomacy menu on another empire's tile.
- The browser's own right-click menu, image dragging and middle-click scrolling are turned off on the map.

## 12. Saving

- **Save** stores the game in the browser; **Load** restores it.
- **Export save** downloads the game as a `.mapsim.json` file; **Import save** opens one (also from the setup screen).
- A save holds the full game state, the empire names and which empire you play.
- Saves are tied to the engine's save format version (currently 10). Saves from an older version can't be loaded, and the game says so instead of loading bad data.

## 13. Other tabs

- **Map**: the original sandbox, where empires are placed and grown instantly on a map.
- **Editor**: paints terrain and resources and exports map files.

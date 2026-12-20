// TypeScript mirrors of the JSON exchanged with the WASM `Game` (rust_simulator/engine-wasm/src/game.rs).
// Rust enums use serde's default external tagging: `{ "Expand": { budget } }`,
// unit variants are plain strings ("NotEnoughGold"), and `Result` is `{ Ok: ... } | { Err: ... }`.

/** What a border part does this turn. Only Attack has an effect so far. */
export type Stance = 'Attack' | 'Defend' | 'Hold';

export type Order =
    | { PlaceCapital: { tile: number } }
    | { SetBorder: { tiles: number[]; stance: Stance } }
    | { Expand: { budget: number } }
    | { BuildCity: { tile: number } };

export type Rejection =
    | 'OutOfBounds'
    | 'NotLiveable'
    | { TileOwned: { owner: number } }
    | 'NotYourTile'
    | 'CityExists'
    | 'NoCapital'
    | 'AlreadyHasCapital'
    | 'NotEnoughGold'
    | 'NoArmy'
    | 'ZeroBudget'
    | { NotBorderTile: { tile: number } }
    | 'BadBorderSize'
    | 'NoAttackBorder'
    | 'DuplicateExpand'
    | 'TooManyOrders'
    | 'Eliminated';

export type OrderEffect =
    | { CapitalPlaced: { city: number } }
    | { CityBuilt: { city: number; gold_spent: number } }
    | { BorderSet: { stance: Stance; tiles: number } }
    | { Expanded: { budget: number; gold_spent: number; army_spent: number; tiles_claimed: number } };

export interface OrderReport {
    seat: number;
    index: number;
    result: { Ok: OrderEffect } | { Err: Rejection };
}

export type GameEvent =
    | { Income: { seat: number; amount: number; army: number; army_lost: number } }
    | { CapitalPlaced: { seat: number; tile: number; city: number } }
    | { CityBuilt: { seat: number; tile: number; city: number } }
    | { Victory: { seats: number[] } };

export interface TurnResult {
    turn: number;
    reports: OrderReport[];
    events: GameEvent[];
    tilesClaimed: number;
    winners: number[];
}

export interface PreviewResult {
    reports: OrderReport[];
    tilesClaimed: number;
}

export interface EmpireInfo {
    seat: number;
    color: number;
    treasury: number;
    income: number;
    army: number;
    /** Army raised next turn, before the cap. */
    armyIncome: number;
    /** Most army the empire can hold with its current territory. */
    armyCap: number;
    landTiles: number;
    landShare: number;
    /** Average zone of control (0–100) over owned land. */
    avgControl: number;
    capitalTile: number | null;
    cities: number;
    eliminated: boolean;
}

export interface CityInfo {
    id: number;
    tile: number;
    owner: number;
    level: number;
    isCapital: boolean;
}

export interface TileInfo {
    terrain: string;
    resource: string;
    resourceValue: number;
    owner: number | null;
    city: number | null;
    /** Zone of control, 0–100 (0 when neutral). */
    control: number;
}

export interface RulesInfo {
    victoryPercent: number;
    rules: {
        base_income: number;
        tile_income_per_100: number;
        resource_income_pct: number;
        city_income: number;
        city_cost: number;
        expansion_price_pct: number;
        capital_claim_budget: number;
        capital_control: number;
        capital_control_range: number;
        city_control: number;
        city_control_range: number;
        min_control: number;
        army_base_income: number;
        army_tile_income_per_100: number;
        army_city_income: number;
        expansion_army_pct: number;
        army_cap_base: number;
        army_cap_per_100_tiles: number;
        army_cap_per_city_level: number;
    };
}

export interface GameSetup {
    players: { color: number; costs: number[]; startTiles?: number }[];
    victoryPercent?: number;
    startingTreasury?: number;
    startingArmy?: number;
    seed?: number;
}

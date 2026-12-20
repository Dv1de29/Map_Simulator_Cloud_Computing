//! Economy and building rules: **every** decision about gold and cities lives in this file.
//!
//! Turn resolution (`turn.rs`) never does gold arithmetic or city checks itself. It asks this
//! module:
//! - [`income`]: how much gold an empire earns this turn, from an [`EconomySnapshot`].
//! - [`expansion_price`]: how much gold claiming a tile costs, from its path cost.
//! - [`army_income`], [`army_cap`], [`expansion_army_price`]: the army, which is earned like gold
//!   (per-tile part scaled by control), capped by territory, and spent when expanding.
//! - [`city_build_cost`]: whether a city may be built on a tile, and its price.
//! - [`can_place_capital`]: whether a capital may be placed on a tile.
//! - [`capital_control`], [`city_control`], [`clamp_control`]: the zone of control (see
//!   `control.rs`), which also scales per-tile income.
//!
//! To change a rule, change the function here. If a new rule needs more inputs, add a field to
//! [`EconomySnapshot`] (filled in one place, `EconomySnapshot::collect`) or read it from the
//! `GameState` passed in. The numbers themselves are in [`Rules`], which is part of the game
//! settings, so each game keeps the numbers it started with.

use serde::{Deserialize, Serialize};

use crate::{
    control::DIST_SCALE,
    order::Rejection,
    state::{GameState, Seat},
};

/// Tunable numbers for the economy. Stored in `GameSettings`, locked when the game starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    /// Gold every empire with a capital earns each turn.
    pub base_income: u32,
    /// Gold per 100 owned land tiles each turn (150 = 1.5 gold per tile).
    pub tile_income_per_100: u32,
    /// Percent of a resource's value earned each turn for each owned tile with that resource.
    pub resource_income_pct: u32,
    /// Gold per city level each turn.
    pub city_income: u32,
    /// Gold to build a city.
    pub city_cost: u32,
    /// Gold per 100 points of path cost when expanding (100 = gold equals path cost).
    pub expansion_price_pct: u32,
    /// Free path-cost radius claimed around a newly placed capital.
    pub capital_claim_budget: u32,
    /// Control on the capital tile; falls off linearly to 0 at `capital_control_range` tiles.
    pub capital_control: u32,
    pub capital_control_range: u32,
    /// Control a city adds on its own tile, per city level; falls off linearly to 0 at
    /// `city_control_range` tiles. Added on top of the capital's control (capped at 100).
    pub city_control: u32,
    pub city_control_range: u32,
    /// Lowest control of any owned tile, however remote.
    pub min_control: u32,
    /// Army every empire with a capital raises each turn.
    pub army_base_income: u32,
    /// Army per 100 fully controlled land tiles each turn (scaled by control, like gold).
    pub army_tile_income_per_100: u32,
    /// Army per city level each turn.
    pub army_city_income: u32,
    /// Army per 100 points of path cost when expanding, rounded up (10 = a plain tile at cost 15
    /// takes 2 army).
    pub expansion_army_pct: u32,
    /// Army cap: a flat part, plus per 100 owned land tiles, plus per city level. Army above
    /// the cap is lost when the turn's army is raised.
    pub army_cap_base: u32,
    pub army_cap_per_100_tiles: u32,
    pub army_cap_per_city_level: u32,
    /// Capturing an enemy tile costs this % of the neutral price, plus `capture_control_pct`
    /// × the defender's control (0–100) / 100, then × `hold_defense_pct` / 100 if the defender
    /// marked the tile Hold this turn. Applies to gold and army alike.
    pub capture_base_pct: u32,
    pub capture_control_pct: u32,
    pub hold_defense_pct: u32,
}

impl Rules {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.capital_control_range == 0 || self.city_control_range == 0 {
            return Err("control ranges must be at least 1 tile".into());
        }
        if self.min_control > MAX_CONTROL {
            return Err(format!("min_control must be 0–{MAX_CONTROL}, got {}", self.min_control));
        }
        Ok(())
    }
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            base_income: 50,
            tile_income_per_100: 150,
            resource_income_pct: 10,
            city_income: 25,
            city_cost: 200,
            expansion_price_pct: 100,
            capital_claim_budget: 150,
            capital_control: 100,
            capital_control_range: 60,
            city_control: 50,
            city_control_range: 20,
            min_control: 10,
            army_base_income: 10,
            army_tile_income_per_100: 50,
            army_city_income: 10,
            expansion_army_pct: 10,
            army_cap_base: 100,
            army_cap_per_100_tiles: 200,
            army_cap_per_city_level: 50,
            capture_base_pct: 150,
            capture_control_pct: 150,
            hold_defense_pct: 200,
        }
    }
}

/// Highest control a tile can have.
pub const MAX_CONTROL: u32 = 100;

/// Everything `income` may depend on, for one empire, gathered in one pass over the map.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EconomySnapshot {
    pub has_capital: bool,
    /// Owned liveable tiles.
    pub land_tiles: u64,
    /// Sum of control (0–100) over owned liveable tiles: 100 per fully controlled tile.
    pub land_control: u64,
    /// Sum of `Resource::value() × control` over owned tiles (divide by 100 for full value).
    pub resource_control: u64,
    pub cities: u64,
    /// Sum of city levels.
    pub city_levels: u64,
}

impl EconomySnapshot {
    /// One snapshot per seat, from a single pass over the tiles.
    pub fn collect(state: &GameState) -> Vec<EconomySnapshot> {
        let mut snapshots = vec![EconomySnapshot::default(); state.player_count()];
        let map = state.map();
        for tile in 0..map.len() {
            if let Some(seat) = state.owner(tile) {
                let s = &mut snapshots[seat as usize];
                let control = u64::from(state.control(tile));
                if map.terrain(tile).is_liveable() {
                    s.land_tiles += 1;
                    s.land_control += control;
                }
                s.resource_control += u64::from(map.resource(tile).value()) * control;
            }
        }
        for city in state.cities() {
            let s = &mut snapshots[city.owner as usize];
            s.cities += 1;
            s.city_levels += u64::from(city.level);
        }
        for empire in state.empires() {
            snapshots[empire.seat as usize].has_capital = empire.capital_city.is_some();
        }
        snapshots
    }
}

/// Gold earned this turn. Empires that haven't placed a capital earn nothing.
/// Per-tile income (land and resources) is scaled by each tile's control: a tile at 100 control
/// pays in full, a tile at 30 pays 30%. Base and city income are not scaled.
pub fn income(rules: &Rules, s: &EconomySnapshot) -> u32 {
    if !s.has_capital {
        return 0;
    }
    let total = u64::from(rules.base_income)
        + s.land_control * u64::from(rules.tile_income_per_100) / (100 * 100)
        + s.resource_control * u64::from(rules.resource_income_pct) / (100 * 100)
        + s.city_levels * u64::from(rules.city_income);
    total.min(u64::from(u32::MAX)) as u32
}

/// Army raised this turn. Empires without a capital raise nothing. The per-tile part is scaled by
/// each tile's control, exactly like gold income; base and city army are not.
pub fn army_income(rules: &Rules, s: &EconomySnapshot) -> u32 {
    if !s.has_capital {
        return 0;
    }
    let total = u64::from(rules.army_base_income)
        + s.land_control * u64::from(rules.army_tile_income_per_100) / (100 * 100)
        + s.city_levels * u64::from(rules.army_city_income);
    total.min(u64::from(u32::MAX)) as u32
}

/// Most army an empire can hold, from its territory.
pub fn army_cap(rules: &Rules, s: &EconomySnapshot) -> u32 {
    let total = u64::from(rules.army_cap_base)
        + s.land_tiles * u64::from(rules.army_cap_per_100_tiles) / 100
        + s.city_levels * u64::from(rules.army_cap_per_city_level);
    total.min(u64::from(u32::MAX)) as u32
}

/// Army to claim a tile reached with `path_cost`, rounded up so every claim costs some army
/// (unless `expansion_army_pct` is 0).
pub fn expansion_army_price(rules: &Rules, path_cost: u32) -> u32 {
    let price = (u64::from(path_cost) * u64::from(rules.expansion_army_pct)).div_ceil(100);
    price.min(u64::from(u32::MAX)) as u32
}

/// Price multiplier (in %) for capturing an enemy tile with `control` (0–100), `held` if the
/// defender marked it Hold this turn. 100 = the neutral price.
pub fn capture_multiplier_pct(rules: &Rules, control: u8, held: bool) -> u64 {
    let pct = u64::from(rules.capture_base_pct) + u64::from(control) * u64::from(rules.capture_control_pct) / 100;
    if held { pct * u64::from(rules.hold_defense_pct) / 100 } else { pct }
}

/// `(gold, army)` to capture an enemy tile reached with `path_cost` (see `capture_multiplier_pct`).
pub fn capture_price(rules: &Rules, path_cost: u32, control: u8, held: bool) -> (u32, u32) {
    let pct = capture_multiplier_pct(rules, control, held);
    let scale = |price: u32| (u64::from(price) * pct).div_ceil(100).min(u64::from(u32::MAX)) as u32;
    (scale(expansion_price(rules, path_cost)), scale(expansion_army_price(rules, path_cost)))
}

/// Gold to claim a tile reached with `path_cost` (summed step costs since owned territory).
pub fn expansion_price(rules: &Rules, path_cost: u32) -> u32 {
    let price = u64::from(path_cost) * u64::from(rules.expansion_price_pct) / 100;
    price.min(u64::from(u32::MAX)) as u32
}

/// Whether `seat` may build a city on `tile`; `Ok(price)` if so. The caller checks the treasury.
/// Current rule: any liveable tile of your own territory without a city.
pub fn city_build_cost(state: &GameState, seat: Seat, tile: usize) -> Result<u32, Rejection> {
    if tile >= state.map().len() {
        return Err(Rejection::OutOfBounds);
    }
    if state.owner(tile) != Some(seat) {
        return Err(Rejection::NotYourTile);
    }
    if !state.map().terrain(tile).is_liveable() {
        return Err(Rejection::NotLiveable);
    }
    if state.city_at(tile).is_some() {
        return Err(Rejection::CityExists);
    }
    Ok(state.settings().rules.city_cost)
}

/// Linear falloff: `peak` at distance 0, 0 at `range_tiles` (distance in `1/DIST_SCALE` tiles).
fn linear_falloff(peak: u32, range_tiles: u32, distance: u64) -> u32 {
    let range = u64::from(range_tiles) * DIST_SCALE;
    if distance >= range {
        return 0;
    }
    (u64::from(peak) * (range - distance) / range) as u32
}

/// Control the capital projects onto one of its empire's tiles at `distance`.
pub fn capital_control(rules: &Rules, distance: u64) -> u32 {
    linear_falloff(rules.capital_control, rules.capital_control_range, distance)
}

/// Control a (non-capital) city of `level` adds onto one of its empire's tiles at `distance`.
pub fn city_control(rules: &Rules, level: u8, distance: u64) -> u32 {
    linear_falloff(rules.city_control.saturating_mul(u32::from(level)), rules.city_control_range, distance)
}

/// Final control of an owned tile from the summed contributions.
pub fn clamp_control(rules: &Rules, raw: u32) -> u8 {
    raw.clamp(rules.min_control.min(MAX_CONTROL), MAX_CONTROL) as u8
}

/// Whether `seat` may place its capital on `tile`. Capitals are free.
pub fn can_place_capital(state: &GameState, seat: Seat, tile: usize) -> Result<(), Rejection> {
    if state.empire(seat).is_some_and(|e| e.capital_city.is_some()) {
        return Err(Rejection::AlreadyHasCapital);
    }
    if tile >= state.map().len() {
        return Err(Rejection::OutOfBounds);
    }
    if !state.map().terrain(tile).is_liveable() {
        return Err(Rejection::NotLiveable);
    }
    if let Some(owner) = state.owner(tile) {
        return Err(Rejection::TileOwned { owner });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn income_formula() {
        let rules = Rules::default();
        let s = EconomySnapshot {
            has_capital: true,
            land_tiles: 200,
            land_control: 200 * 100,
            resource_control: 250 * 100,
            cities: 2,
            city_levels: 3,
        };
        // Full control: 50 base + 300 tiles + 25 resources + 75 cities
        assert_eq!(income(&rules, &s), 450);
        assert_eq!(income(&rules, &EconomySnapshot { has_capital: false, ..s.clone() }), 0);
        // Half control halves tile and resource income only: 50 + 150 + 12 + 75
        let half = EconomySnapshot { land_control: 200 * 50, resource_control: 250 * 50, ..s };
        assert_eq!(income(&rules, &half), 287);
    }

    #[test]
    fn control_falloff() {
        let rules = Rules::default();
        let tiles = |n: u64| n * DIST_SCALE;
        assert_eq!(capital_control(&rules, 0), 100);
        assert_eq!(capital_control(&rules, tiles(30)), 50);
        assert_eq!(capital_control(&rules, tiles(60)), 0);
        assert_eq!(city_control(&rules, 1, 0), 50);
        assert_eq!(city_control(&rules, 2, 0), 100);
        assert_eq!(city_control(&rules, 1, tiles(10)), 25);
        assert_eq!(clamp_control(&rules, 0), 10);
        assert_eq!(clamp_control(&rules, 180), 100);
    }

    #[test]
    fn expansion_price_scales_and_saturates() {
        let mut rules = Rules::default();
        assert_eq!(expansion_price(&rules, 15), 15);
        rules.expansion_price_pct = 50;
        assert_eq!(expansion_price(&rules, 15), 7);
        rules.expansion_price_pct = u32::MAX;
        assert_eq!(expansion_price(&rules, u32::MAX), u32::MAX);
    }
}

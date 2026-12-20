//! Economy and building rules: **every** decision about gold and cities lives in this file.
//!
//! Turn resolution (`turn.rs`) never does gold arithmetic or city checks itself. It asks this
//! module:
//! - [`income`]: how much gold an empire earns this turn, from an [`EconomySnapshot`].
//! - [`expansion_price`]: how much gold claiming a tile costs, from its path cost.
//! - [`city_build_cost`]: whether a city may be built on a tile, and its price.
//! - [`can_place_capital`]: whether a capital may be placed on a tile.
//!
//! To change a rule, change the function here. If a new rule needs more inputs, add a field to
//! [`EconomySnapshot`] (filled in one place, `EconomySnapshot::collect`) or read it from the
//! `GameState` passed in. The numbers themselves are in [`Rules`], which is part of the game
//! settings, so each game keeps the numbers it started with.

use serde::{Deserialize, Serialize};

use crate::{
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
    /// Free path-cost budget claimed around a newly placed capital.
    pub capital_claim_budget: u32,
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
        }
    }
}

/// Everything `income` may depend on, for one empire, gathered in one pass over the map.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EconomySnapshot {
    pub has_capital: bool,
    /// Owned liveable tiles.
    pub land_tiles: u64,
    /// Sum of `Resource::value()` over owned tiles.
    pub resource_value: u64,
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
                if map.terrain(tile).is_liveable() {
                    s.land_tiles += 1;
                }
                s.resource_value += u64::from(map.resource(tile).value());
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
pub fn income(rules: &Rules, s: &EconomySnapshot) -> u32 {
    if !s.has_capital {
        return 0;
    }
    let total = u64::from(rules.base_income)
        + s.land_tiles * u64::from(rules.tile_income_per_100) / 100
        + s.resource_value * u64::from(rules.resource_income_pct) / 100
        + s.city_levels * u64::from(rules.city_income);
    total.min(u64::from(u32::MAX)) as u32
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
            resource_value: 250,
            cities: 2,
            city_levels: 3,
        };
        // 50 base + 300 tiles + 25 resources + 75 cities
        assert_eq!(income(&rules, &s), 450);
        assert_eq!(income(&rules, &EconomySnapshot { has_capital: false, ..s }), 0);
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

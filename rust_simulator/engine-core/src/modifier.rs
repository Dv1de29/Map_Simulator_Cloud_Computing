//! Cost bonuses ("modifiers") and the effective-cost formula (MULTYPLAYER.md §4.1).
//!
//! An empire's base costs are fixed for the whole game. Bonuses are stored separately and the
//! effective costs are always *derived* from base + active modifiers, never written back.

use serde::{Deserialize, Serialize};

use crate::{cost::CostTable, resource::Resource, state::CityId, terrain::Terrain};

/// Percentages can never bring a cost below this share of `base + flat`.
pub const MIN_PERCENT: i128 = 10;

/// What granted a modifier. Losing the source (e.g. a city) removes the modifier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModifierSource {
    /// Controlling tiles with this resource.
    Resource(Resource),
    /// A city or one of its improvements.
    City(CityId),
    /// Membership in an alliance.
    Alliance,
    /// A temporary event, identified by an event id.
    Event(u32),
}

/// One cost bonus or penalty for one terrain type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifier {
    pub source: ModifierSource,
    pub terrain: Terrain,
    /// Added to the base cost (negative = cheaper).
    pub add_flat: i32,
    /// Added to the percentage, where 100 = unchanged (negative = cheaper).
    pub add_pct: i32,
    /// The modifier is active while `turn < expires_turn`. `None` = permanent.
    pub expires_turn: Option<u32>,
}

impl Modifier {
    pub fn is_active(&self, turn: u32) -> bool {
        self.expires_turn.is_none_or(|expires| turn < expires)
    }
}

/// Effective cost per terrain, using integer maths only:
///
/// ```text
/// flat = sum(add_flat of active modifiers for this terrain)
/// pct  = sum(add_pct  of active modifiers for this terrain)
/// effective = max(1, max(0, base + flat) * max(MIN_PERCENT, 100 + pct) / 100)
/// ```
///
/// Flat values and percentages are each *summed* before being applied once, so the result
/// doesn't depend on the order the modifiers were gained in.
pub fn effective_costs(base: &CostTable, modifiers: &[Modifier], turn: u32) -> CostTable {
    let mut costs = [0u32; Terrain::COUNT];
    for terrain in Terrain::ALL {
        let (flat, pct) = modifiers
            .iter()
            .filter(|m| m.terrain == terrain && m.is_active(turn))
            // i128: sums of i32 and products with u32 can't overflow, whatever the inputs.
            .fold((0i128, 0i128), |(flat, pct), m| {
                (flat + i128::from(m.add_flat), pct + i128::from(m.add_pct))
            });

        let base_plus_flat = (i128::from(base.get(terrain)) + flat).max(0);
        let percent = (100 + pct).max(MIN_PERCENT);
        let effective = (base_plus_flat * percent / 100).clamp(1, i128::from(u32::MAX));
        costs[terrain.index()] = effective as u32;
    }
    CostTable::new(costs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: CostTable = CostTable::new([999, 25, 10, 15, 80, 60, 20, 100]);

    fn modifier(terrain: Terrain, add_flat: i32, add_pct: i32, expires_turn: Option<u32>) -> Modifier {
        Modifier { source: ModifierSource::Event(0), terrain, add_flat, add_pct, expires_turn }
    }

    #[test]
    fn no_modifiers_means_base_costs() {
        assert_eq!(effective_costs(&BASE, &[], 0), BASE);
    }

    #[test]
    fn example_from_the_design_doc() {
        // Mountain 80, Coal −10% and Highlands city −20% → 80 × 70 / 100 = 56
        let mods = [
            modifier(Terrain::Mountain, 0, -10, None),
            modifier(Terrain::Mountain, 0, -20, None),
        ];
        assert_eq!(effective_costs(&BASE, &mods, 0).get(Terrain::Mountain), 56);
        // other terrains untouched
        assert_eq!(effective_costs(&BASE, &mods, 0).get(Terrain::Plain), 15);
    }

    #[test]
    fn flat_then_percent() {
        // Desert (60 + 15) × 80 / 100 = 60
        let mods = [
            modifier(Terrain::Desert, 15, 0, None),
            modifier(Terrain::Desert, 0, -20, None),
        ];
        assert_eq!(effective_costs(&BASE, &mods, 0).get(Terrain::Desert), 60);
    }

    #[test]
    fn order_of_modifiers_does_not_matter() {
        let a = modifier(Terrain::Forest, 7, -33, None);
        let b = modifier(Terrain::Forest, -3, 12, None);
        let c = modifier(Terrain::Forest, 5, -9, None);
        let one = effective_costs(&BASE, &[a.clone(), b.clone(), c.clone()], 0);
        let two = effective_costs(&BASE, &[c, a, b], 0);
        assert_eq!(one, two);
    }

    #[test]
    fn percent_floor_and_minimum_cost() {
        // −500% is capped at 10% of base: 80 × 10 / 100 = 8
        let mods = [modifier(Terrain::Mountain, 0, -500, None)];
        assert_eq!(effective_costs(&BASE, &mods, 0).get(Terrain::Mountain), 8);
        // a huge flat reduction never goes below 1
        let mods = [modifier(Terrain::Plain, -1000, 0, None)];
        assert_eq!(effective_costs(&BASE, &mods, 0).get(Terrain::Plain), 1);
    }

    #[test]
    fn expired_modifiers_are_ignored() {
        let mods = [modifier(Terrain::Plain, 10, 0, Some(5))];
        assert_eq!(effective_costs(&BASE, &mods, 4).get(Terrain::Plain), 25);
        assert_eq!(effective_costs(&BASE, &mods, 5).get(Terrain::Plain), 15);
    }

    #[test]
    fn never_overflows() {
        let huge = CostTable::new([u32::MAX; Terrain::COUNT]);
        let mods = [modifier(Terrain::Ice, i32::MAX, i32::MAX, None)];
        assert_eq!(effective_costs(&huge, &mods, 0).get(Terrain::Ice), u32::MAX);
    }
}

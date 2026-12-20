//! Movement costs. `step_cost` is the **only** place the cost of moving between two tiles is
//! defined, so browser previews and server turn resolution can never disagree.

use serde::{Deserialize, Serialize};

use crate::terrain::Terrain;

/// Moving between watery and non-watery terrain costs `cost[Water] × TRANSITION_MULTIPLIER` extra.
pub const TRANSITION_MULTIPLIER: u32 = 3;

/// Cost used for entries missing from a too-short settings slice.
pub const MISSING_COST: u32 = 9999;

/// Movement cost per terrain type, indexed by `Terrain`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CostTable([u32; Terrain::COUNT]);

impl CostTable {
    pub const fn new(costs: [u32; Terrain::COUNT]) -> CostTable {
        CostTable(costs)
    }

    /// Builds a table from a settings slice (as sent by the frontend). Missing entries get
    /// `missing`; extra entries are ignored.
    pub fn from_slice(settings: &[u32], missing: u32) -> CostTable {
        let mut costs = [missing; Terrain::COUNT];
        for (slot, &cost) in costs.iter_mut().zip(settings) {
            *slot = cost;
        }
        CostTable(costs)
    }

    pub fn get(&self, terrain: Terrain) -> u32 {
        self.0[terrain.index()]
    }

    pub fn as_array(&self) -> &[u32; Terrain::COUNT] {
        &self.0
    }
}

/// Cost of moving from a `from` tile onto a neighbouring `to` tile, or `None` if `to` can't be
/// entered. `Unknown` terrain is impassable. Never overflows.
pub fn step_cost(from: Terrain, to: Terrain, costs: &CostTable) -> Option<u32> {
    if to == Terrain::Unknown {
        return None;
    }
    let penalty = if from.is_watery() != to.is_watery() {
        costs.get(Terrain::Water).saturating_mul(TRANSITION_MULTIPLIER)
    } else {
        0
    };
    Some(costs.get(to).saturating_add(penalty))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TERRAINS: [Terrain; Terrain::COUNT] = [
        Terrain::Unknown,
        Terrain::Water,
        Terrain::River,
        Terrain::Plain,
        Terrain::Mountain,
        Terrain::Desert,
        Terrain::Forest,
        Terrain::Ice,
    ];
    const COSTS: CostTable = CostTable::new([999, 25, 10, 15, 80, 60, 20, 100]);

    #[test]
    fn every_terrain_pair() {
        for from in TERRAINS {
            for to in TERRAINS {
                let expected = if to == Terrain::Unknown {
                    None
                } else if from.is_watery() != to.is_watery() {
                    Some(COSTS.get(to) + 25 * TRANSITION_MULTIPLIER)
                } else {
                    Some(COSTS.get(to))
                };
                assert_eq!(step_cost(from, to, &COSTS), expected, "{from:?} -> {to:?}");
            }
        }
    }

    #[test]
    fn examples() {
        assert_eq!(step_cost(Terrain::Plain, Terrain::Mountain, &COSTS), Some(80));
        assert_eq!(step_cost(Terrain::Plain, Terrain::Water, &COSTS), Some(25 + 75));
        assert_eq!(step_cost(Terrain::Water, Terrain::River, &COSTS), Some(10)); // both watery
        assert_eq!(step_cost(Terrain::River, Terrain::Plain, &COSTS), Some(15 + 75));
        assert_eq!(step_cost(Terrain::Plain, Terrain::Unknown, &COSTS), None);
    }

    #[test]
    fn never_overflows() {
        let huge = CostTable::new([u32::MAX; Terrain::COUNT]);
        assert_eq!(step_cost(Terrain::Plain, Terrain::Water, &huge), Some(u32::MAX));
    }

    #[test]
    fn from_slice_pads_and_truncates() {
        assert_eq!(
            CostTable::from_slice(&[1, 2], 7).as_array(),
            &[1, 2, 7, 7, 7, 7, 7, 7]
        );
        assert_eq!(
            CostTable::from_slice(&[1; 10], 7).as_array(),
            &[1; Terrain::COUNT]
        );
    }
}

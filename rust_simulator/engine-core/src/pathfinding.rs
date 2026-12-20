use std::{cmp::Ordering, collections::BinaryHeap};

use crate::{
    cost::{CostTable, step_cost},
    error::EngineError,
    map::Map,
};

/// Priority-queue entry for Dijkstra.
///
/// `BinaryHeap` pops the *greatest* element, so the ordering is reversed where lower should win.
/// Pop order: lowest cost, then highest tile index. Every field takes part in the ordering, so
/// `Ord` agrees with `Eq` and the pop order never depends on heap internals.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) struct State {
    pub cost: u32,
    pub index: usize,
}

impl Ord for State {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .cmp(&self.cost)
            .then_with(|| self.index.cmp(&other.index))
    }
}

impl PartialOrd for State {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Priority-queue entry for multi-empire growth.
///
/// Pop order: lowest `sort_cost`, then lowest `true_cost`, then highest tile index, then lowest
/// empire id. The last key decides which empire wins a tile both reach at identical cost.
/// (Multiplayer replaces "lowest empire id" with the rotating initiative order.)
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) struct AutoGrowState {
    /// Path cost, optionally discounted by the tile's resource value.
    pub sort_cost: u32,
    /// Actual path cost.
    pub true_cost: u32,
    pub index: usize,
    pub empire_id: u32,
}

impl Ord for AutoGrowState {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .sort_cost
            .cmp(&self.sort_cost)
            .then_with(|| other.true_cost.cmp(&self.true_cost))
            .then_with(|| self.index.cmp(&other.index))
            .then_with(|| other.empire_id.cmp(&self.empire_id))
    }
}

impl PartialOrd for AutoGrowState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Path cost from `(start_x, start_y)` to every tile. Unreachable tiles are `u32::MAX`.
pub fn distance_map(
    map: &Map,
    start_x: usize,
    start_y: usize,
    costs: &CostTable,
) -> Result<Vec<u32>, EngineError> {
    let start_index = map.index_of(start_x, start_y)?;
    let mut dist = vec![u32::MAX; map.len()];
    let mut pq = BinaryHeap::new();

    pq.push(State { cost: 0, index: start_index });
    dist[start_index] = 0;

    while let Some(State { cost, index }) = pq.pop() {
        if cost > dist[index] {
            continue;
        }
        let from = map.terrain(index);

        for neighbor in map.neighbors(index) {
            let Some(step) = step_cost(from, map.terrain(neighbor), costs) else {
                continue;
            };
            let new_cost = cost.saturating_add(step);
            if new_cost < dist[neighbor] {
                dist[neighbor] = new_cost;
                pq.push(State { cost: new_cost, index: neighbor });
            }
        }
    }

    Ok(dist)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COSTS: CostTable = CostTable::new([999, 25, 10, 15, 80, 60, 20, 100]);

    #[test]
    fn distances_on_a_line() {
        // P P M P
        let map = Map::parse("PPMP", None).unwrap();
        assert_eq!(distance_map(&map, 0, 0, &COSTS).unwrap(), vec![0, 15, 95, 110]);
    }

    #[test]
    fn water_transition_adds_penalty() {
        // Entering water costs water (25) + transition (25 × 3)
        let map = Map::parse("PW", None).unwrap();
        assert_eq!(distance_map(&map, 0, 0, &COSTS).unwrap()[1], 25 + 75);
    }

    #[test]
    fn takes_the_cheaper_detour() {
        // P M P
        // P P P   around the mountain (4 × 15 = 60) beats over it (80 + 15)
        let map = Map::parse("PMP\nPPP", None).unwrap();
        assert_eq!(distance_map(&map, 0, 0, &COSTS).unwrap()[2], 60);
    }

    #[test]
    fn unknown_tiles_block_movement() {
        // P ? P   the only path crosses an unknown tile
        let map = Map::parse("P?P", None).unwrap();
        assert_eq!(distance_map(&map, 0, 0, &COSTS).unwrap(), vec![0, u32::MAX, u32::MAX]);
    }

    #[test]
    fn rejects_start_outside_the_map() {
        let map = Map::parse("PP", None).unwrap();
        assert_eq!(
            distance_map(&map, 2, 0, &COSTS),
            Err(EngineError::OutOfBounds { x: 2, y: 0 })
        );
    }

    #[test]
    fn heap_pops_in_documented_order() {
        let mut heap = BinaryHeap::from(vec![
            AutoGrowState { sort_cost: 5, true_cost: 5, index: 1, empire_id: 2 },
            AutoGrowState { sort_cost: 5, true_cost: 5, index: 1, empire_id: 1 },
            AutoGrowState { sort_cost: 5, true_cost: 4, index: 0, empire_id: 3 },
            AutoGrowState { sort_cost: 3, true_cost: 9, index: 0, empire_id: 4 },
        ]);
        let order: Vec<u32> = std::iter::from_fn(|| heap.pop()).map(|s| s.empire_id).collect();
        // lowest sort_cost (4), then lowest true_cost (3), then the tie goes to the lowest id (1, 2)
        assert_eq!(order, vec![4, 3, 1, 2]);
    }
}

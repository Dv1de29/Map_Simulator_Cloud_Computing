use std::{cmp::Ordering, collections::BinaryHeap};

use crate::map::Map;

/// The four orthogonal neighbour offsets.
pub(crate) const DIRECTIONS: [(i32, i32); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];

/// Priority-queue entry for Dijkstra: lowest cost first.
#[derive(Copy, Clone, Eq, PartialEq)]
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

/// Priority-queue entry for multi-empire growth: lowest `sort_cost` first, then lowest `true_cost`.
#[derive(Copy, Clone, Eq, PartialEq)]
pub(crate) struct AutoGrowState {
    /// Primary sort key: path cost, optionally discounted by the tile's resource value.
    pub sort_cost: u32,
    /// Secondary sort key: actual path cost.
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
    }
}

impl PartialOrd for AutoGrowState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Path cost from `start_index` to every tile, using `settings` as the per-terrain cost table.
/// Unreachable tiles are `u32::MAX`.
pub fn distance_map(map: &Map, start_index: usize, settings: &[u32]) -> Vec<u32> {
    let width = map.width();
    let height = map.height();
    let mut dist = vec![u32::MAX; map.len()];

    let mut costs: [u32; 8] = [9999; 8];
    for (i, &cost) in settings.iter().enumerate() {
        costs[i] = cost;
    }

    let mut pq = BinaryHeap::new();
    pq.push(State { cost: 0, index: start_index });
    dist[start_index] = 0;

    while let Some(State { cost, index }) = pq.pop() {
        if cost > dist[index] {
            continue;
        }

        let x = (index % width) as i32;
        let y = (index / width) as i32;
        let current_terrain = map.tiles[index];

        for (dx, dy) in DIRECTIONS {
            let nx = x + dx;
            let ny = y + dy;
            if nx < 0 || nx >= width as i32 || ny < 0 || ny >= height as i32 {
                continue;
            }

            let neib_idx = (ny as usize * width) + (nx as usize);
            let neib_terrain = map.tiles[neib_idx];

            let move_cost = costs[neib_terrain as usize];
            let is_transition = current_terrain.is_watery() != neib_terrain.is_watery();
            let penalty = if is_transition { costs[1] * 3 } else { 0 };
            let new_cost = cost.saturating_add(move_cost).saturating_add(penalty);

            if new_cost < dist[neib_idx] {
                dist[neib_idx] = new_cost;
                pq.push(State { cost: new_cost, index: neib_idx });
            }
        }
    }

    dist
}

#[cfg(test)]
mod tests {
    use super::*;

    const COSTS: [u32; 8] = [999, 25, 10, 15, 80, 60, 20, 100];

    #[test]
    fn distances_on_a_line() {
        // P P M P
        let map = Map::parse("PPMP", None);
        let dist = distance_map(&map, 0, &COSTS);
        assert_eq!(dist, vec![0, 15, 95, 110]);
    }

    #[test]
    fn water_transition_adds_penalty() {
        // P W : entering water costs water (25) + transition (25 * 3)
        let map = Map::parse("PW", None);
        let dist = distance_map(&map, 0, &COSTS);
        assert_eq!(dist[1], 25 + 75);
    }

    #[test]
    fn takes_the_cheaper_detour() {
        // P M P
        // P P P   going around the mountain is cheaper (4 × 15 = 60 < 80 + 15)
        let map = Map::parse("PMP\nPPP", None);
        let dist = distance_map(&map, 0, &COSTS);
        assert_eq!(dist[2], 60);
    }
}

//! The sandbox world used by today's single-player frontend: place empires, grow them instantly.
//! Multiplayer will use `GameState` and turns instead (see RUST_IMPLEMENTATION.md, steps 4–5).

use std::collections::{BTreeMap, BinaryHeap};

use crate::{
    cost::{CostTable, step_cost},
    error::EngineError,
    map::Map,
    pathfinding::{AutoGrowState, State},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Empire {
    pub id: u32,
    pub color: u32,
    pub size: u32,
    pub cap_index: usize,
    pub costs: CostTable,
}

impl Empire {
    pub fn new(id: u32, color: u32, size: u32, costs: CostTable, cap_index: usize) -> Empire {
        Empire { id, color, size, cap_index, costs }
    }
}

#[derive(Clone, Debug)]
pub struct World {
    map: Map,
    /// Owner empire id per tile; 0 = neutral.
    owners: Vec<u32>,
    /// Path cost from the owning empire's capital, per tile; `u32::MAX` = unclaimed.
    dist_vector: Vec<u32>,
    /// Ordered map: iteration order is deterministic, unlike `HashMap`.
    empires: BTreeMap<u32, Empire>,
}

impl World {
    pub fn new(map_str: &str, resource_str: Option<&str>) -> Result<World, EngineError> {
        Ok(World::from_map(Map::parse(map_str, resource_str)?))
    }

    pub fn from_map(map: Map) -> World {
        let size = map.len();
        World {
            map,
            owners: vec![0; size],
            dist_vector: vec![u32::MAX; size],
            empires: BTreeMap::new(),
        }
    }

    pub fn map(&self) -> &Map {
        &self.map
    }

    /// Map editor access. Terrain changes don't touch ownership.
    pub fn map_mut(&mut self) -> &mut Map {
        &mut self.map
    }

    pub fn width(&self) -> usize {
        self.map.width()
    }

    pub fn height(&self) -> usize {
        self.map.height()
    }

    pub fn owners(&self) -> &[u32] {
        &self.owners
    }

    pub fn empire(&self, empire_id: u32) -> Option<&Empire> {
        self.empires.get(&empire_id)
    }

    pub fn empire_color(&self, empire_id: u32) -> Option<u32> {
        self.empires.get(&empire_id).map(|e| e.color)
    }

    /// Places an empire's capital at `(x, y)` and claims up to `size` neutral tiles around it,
    /// cheapest first. Nothing changes if the input is invalid.
    pub fn add_empire(
        &mut self,
        x: usize,
        y: usize,
        empire_id: u32,
        color: u32,
        size: u32,
        settings: &[u32],
    ) -> Result<(), EngineError> {
        let costs = parse_settings(settings)?;
        let index = self.map.index_of(x, y)?;
        if !self.map.terrain(index).is_liveable() {
            return Err(EngineError::NotLiveable { x, y });
        }
        let owner = self.owners[index];
        if owner != 0 && owner != empire_id {
            return Err(EngineError::TileOwned { x, y, owner });
        }

        self.empires
            .insert(empire_id, Empire::new(empire_id, color, size, costs, index));
        self.claim_territory(index, empire_id, &costs, size);
        Ok(())
    }

    pub fn set_empire_color(&mut self, empire_id: u32, color: u32) {
        if let Some(empire) = self.empires.get_mut(&empire_id) {
            empire.color = color;
        }
    }

    pub fn set_empire_settings(&mut self, empire_id: u32, settings: &[u32]) -> Result<(), EngineError> {
        let costs = parse_settings(settings)?;
        let empire = self
            .empires
            .get_mut(&empire_id)
            .ok_or(EngineError::UnknownEmpire(empire_id))?;
        empire.costs = costs;
        Ok(())
    }

    /// Removes an empire and releases all its tiles.
    pub fn delete_empire(&mut self, empire_id: u32) {
        self.empires.remove(&empire_id);

        for (owner, dist) in self.owners.iter_mut().zip(self.dist_vector.iter_mut()) {
            if *owner == empire_id {
                *owner = 0;
                *dist = u32::MAX;
            }
        }
    }

    /// Dijkstra from the capital, claiming up to `n` liveable neutral tiles in order of path cost.
    /// Tiles owned by other empires are neither claimed nor crossed: borders block expansion.
    /// Water is crossed but never claimed.
    fn claim_territory(&mut self, start_index: usize, empire_id: u32, costs: &CostTable, n: u32) {
        let mut pq = BinaryHeap::<State>::new();
        let mut dist_local = vec![u32::MAX; self.map.len()];

        pq.push(State { cost: 0, index: start_index });
        dist_local[start_index] = 0;

        let mut claimed_count: u32 = 0;

        while let Some(State { cost, index }) = pq.pop() {
            if claimed_count >= n {
                break;
            }
            if cost > dist_local[index] {
                continue;
            }

            if self.map.terrain(index).is_liveable() {
                self.owners[index] = empire_id;
                self.dist_vector[index] = cost;
                claimed_count += 1;
            }

            let from = self.map.terrain(index);
            for neighbor in self.map.neighbors(index) {
                if self.owners[neighbor] != 0 {
                    continue;
                }
                let Some(step) = step_cost(from, self.map.terrain(neighbor), costs) else {
                    continue;
                };
                let new_cost = cost.saturating_add(step);
                if new_cost < dist_local[neighbor] {
                    dist_local[neighbor] = new_cost;
                    pq.push(State { cost: new_cost, index: neighbor });
                }
            }
        }
    }

    /// Grows every empire by up to `size` tiles at once, from their current borders.
    /// With `use_resources`, valuable tiles are preferred: priority = cost / (1 + resource value).
    /// A tile two empires reach at identical cost goes to the lower empire id.
    pub fn auto_grow(&mut self, size: u32, use_resources: bool) {
        let mut pq = BinaryHeap::new();
        let mut grow_counts: BTreeMap<u32, u32> = BTreeMap::new();

        // Seed the queue with every neutral tile bordering an owned tile.
        for index in 0..self.map.len() {
            let owner = self.owners[index];
            if owner == 0 {
                continue;
            }
            let Some(empire) = self.empires.get(&owner) else {
                continue;
            };
            let costs = empire.costs;
            let from_cost = self.dist_vector[index];

            for (neighbor, true_cost) in self.neutral_steps(index, from_cost, &costs) {
                pq.push(AutoGrowState {
                    sort_cost: self.sort_cost(neighbor, true_cost, use_resources),
                    true_cost,
                    index: neighbor,
                    empire_id: owner,
                });
            }
        }

        let mut local_dist = vec![u32::MAX; self.map.len()];

        // Expansion loop
        while let Some(AutoGrowState { true_cost, index, empire_id, .. }) = pq.pop() {
            if self.owners[index] != 0 || true_cost > local_dist[index] {
                continue;
            }

            let current_growth = grow_counts.entry(empire_id).or_insert(0);
            if *current_growth >= size {
                continue;
            }

            if self.map.terrain(index).is_liveable() {
                self.owners[index] = empire_id;
                self.dist_vector[index] = true_cost;
                local_dist[index] = true_cost;
                *current_growth += 1;
            }

            let costs = self.empires[&empire_id].costs;
            for (neighbor, new_true_cost) in self.neutral_steps(index, true_cost, &costs) {
                if new_true_cost < local_dist[neighbor] {
                    local_dist[neighbor] = new_true_cost;
                    pq.push(AutoGrowState {
                        sort_cost: self.sort_cost(neighbor, new_true_cost, use_resources),
                        true_cost: new_true_cost,
                        index: neighbor,
                        empire_id,
                    });
                }
            }
        }
    }

    /// Neutral, enterable neighbours of `index` with the total cost of reaching them.
    fn neutral_steps(
        &self,
        index: usize,
        from_cost: u32,
        costs: &CostTable,
    ) -> impl Iterator<Item = (usize, u32)> + '_ {
        let from = self.map.terrain(index);
        let costs = *costs;
        self.map
            .neighbors(index)
            .filter(|&n| self.owners[n] == 0)
            .filter_map(move |n| {
                step_cost(from, self.map.terrain(n), &costs).map(|s| (n, from_cost.saturating_add(s)))
            })
    }

    fn sort_cost(&self, index: usize, true_cost: u32, use_resources: bool) -> u32 {
        if use_resources {
            true_cost / (1 + self.map.resource(index).value())
        } else {
            true_cost
        }
    }
}

/// Validates a cost settings list from the frontend: exactly one cost per terrain type.
fn parse_settings(settings: &[u32]) -> Result<CostTable, EngineError> {
    if settings.len() != crate::Terrain::COUNT {
        return Err(EngineError::InvalidSettings {
            expected: crate::Terrain::COUNT,
            found: settings.len(),
        });
    }
    Ok(CostTable::from_slice(settings, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const COSTS: [u32; 8] = [999, 25, 10, 15, 80, 60, 20, 100];

    fn world(map: &str) -> World {
        World::new(map, None).unwrap()
    }

    fn owned_by(world: &World, id: u32) -> usize {
        world.owners().iter().filter(|&&o| o == id).count()
    }

    #[test]
    fn add_empire_claims_requested_size() {
        let mut w = world("PPPPP\nPPPPP\nPPPPP");
        w.add_empire(2, 1, 1, 0xFF0000FF, 5, &COSTS).unwrap();
        assert_eq!(owned_by(&w, 1), 5);
        assert_eq!(w.owners()[7], 1); // capital
    }

    #[test]
    fn rejected_water_capital_leaves_no_trace() {
        // Regression: the tile used to be marked as owned before the terrain check.
        let mut w = world("WP");
        assert_eq!(
            w.add_empire(0, 0, 1, 0, 3, &COSTS),
            Err(EngineError::NotLiveable { x: 0, y: 0 })
        );
        assert!(w.empire(1).is_none());
        assert_eq!(w.owners(), &[0, 0]);
    }

    #[test]
    fn add_empire_rejects_out_of_bounds() {
        // Regression: an out-of-range position used to panic.
        let mut w = world("PP\nPP");
        assert_eq!(
            w.add_empire(5, 0, 1, 0, 3, &COSTS),
            Err(EngineError::OutOfBounds { x: 5, y: 0 })
        );
        assert_eq!(
            w.add_empire(0, 2, 1, 0, 3, &COSTS),
            Err(EngineError::OutOfBounds { x: 0, y: 2 })
        );
    }

    #[test]
    fn add_empire_rejects_bad_settings() {
        // Regression: a wrong-length settings list used to panic.
        let mut w = world("PP");
        assert_eq!(
            w.add_empire(0, 0, 1, 0, 1, &[1, 2, 3]),
            Err(EngineError::InvalidSettings { expected: 8, found: 3 })
        );
        assert_eq!(owned_by(&w, 1), 0);
    }

    #[test]
    fn placing_an_empire_never_takes_other_empires_tiles() {
        // Regression: a newly placed empire used to take every tile it was closer to.
        // Empire 1 at x=0 claims x=0..=3. Empire 2 placed at x=5 must stop at the border.
        let mut w = world("PPPPPPPP");
        w.add_empire(0, 0, 1, 0, 4, &COSTS).unwrap();
        w.add_empire(5, 0, 2, 0, 10, &COSTS).unwrap();
        assert_eq!(w.owners(), &[1, 1, 1, 1, 2, 2, 2, 2]);
    }

    #[test]
    fn borders_block_expansion_through_other_empires() {
        // Empire 1 owns the middle column; empire 2 on the left can't reach the right side.
        let mut w = world("PPP");
        w.add_empire(1, 0, 1, 0, 1, &COSTS).unwrap();
        w.add_empire(0, 0, 2, 0, 3, &COSTS).unwrap();
        assert_eq!(w.owners(), &[2, 1, 0]);
    }

    #[test]
    fn capital_on_another_empires_tile_is_rejected() {
        let mut w = world("PPP");
        w.add_empire(0, 0, 1, 0, 3, &COSTS).unwrap();
        assert_eq!(
            w.add_empire(2, 0, 2, 0, 3, &COSTS),
            Err(EngineError::TileOwned { x: 2, y: 0, owner: 1 })
        );
        assert_eq!(w.owners(), &[1, 1, 1]);
    }

    #[test]
    fn water_is_crossed_but_not_claimed() {
        // P W P : the empire crosses the water to claim the far plain.
        let mut w = world("PWP");
        w.add_empire(0, 0, 1, 0, 2, &COSTS).unwrap();
        assert_eq!(w.owners(), &[1, 0, 1]);
    }

    #[test]
    fn set_empire_settings_validates() {
        let mut w = world("PP");
        w.add_empire(0, 0, 1, 0, 1, &COSTS).unwrap();
        assert!(w.set_empire_settings(1, &[1; 8]).is_ok());
        assert_eq!(w.empire(1).unwrap().costs.as_array(), &[1; 8]);
        assert_eq!(
            w.set_empire_settings(1, &[1; 7]),
            Err(EngineError::InvalidSettings { expected: 8, found: 7 })
        );
        assert_eq!(w.set_empire_settings(9, &[1; 8]), Err(EngineError::UnknownEmpire(9)));
    }

    #[test]
    fn delete_empire_releases_tiles() {
        let mut w = world("PPPP");
        w.add_empire(0, 0, 1, 0, 4, &COSTS).unwrap();
        w.delete_empire(1);
        assert_eq!(owned_by(&w, 1), 0);
        assert!(w.empire(1).is_none());
    }

    #[test]
    fn auto_grow_respects_size_per_empire() {
        let mut w = world("PPPPPPPPPP");
        w.add_empire(0, 0, 1, 0, 1, &COSTS).unwrap();
        w.add_empire(9, 0, 2, 0, 1, &COSTS).unwrap();
        w.auto_grow(2, false);
        assert_eq!(owned_by(&w, 1), 3);
        assert_eq!(owned_by(&w, 2), 3);
    }

    #[test]
    fn contested_tile_at_equal_cost_goes_to_lower_empire_id() {
        // Empire 2 at x=0, empire 1 at x=2: both reach the middle plain at cost 15.
        // Insert in both orders to show the result doesn't depend on placement order.
        for order in [[2u32, 1], [1, 2]] {
            let mut w = world("PPP");
            for id in order {
                let x = if id == 2 { 0 } else { 2 };
                w.add_empire(x, 0, id, 0, 1, &COSTS).unwrap();
            }
            w.auto_grow(1, false);
            assert_eq!(w.owners(), &[2, 1, 1], "placement order {order:?}");
        }
    }

    #[test]
    fn unknown_tiles_are_never_crossed() {
        // P ? P P : growth from x=0 can't cross the unknown tile.
        let mut w = world("P?PP");
        w.add_empire(0, 0, 1, 0, 1, &COSTS).unwrap();
        w.auto_grow(5, false);
        assert_eq!(w.owners(), &[1, 0, 0, 0]);
    }

    #[test]
    fn auto_grow_prefers_resources_when_enabled() {
        // From the capital at x=1, both neighbours cost the same; the gold tile wins the single slot.
        let mut w = World::new("PPP", Some("..g")).unwrap();
        w.add_empire(1, 0, 1, 0, 1, &COSTS).unwrap();
        w.auto_grow(1, true);
        assert_eq!(w.owners(), &[0, 1, 1]);
    }
}

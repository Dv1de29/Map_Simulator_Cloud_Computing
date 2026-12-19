//! The sandbox world used by today's single-player frontend: place empires, grow them instantly.
//! Multiplayer will use `GameState` and turns instead (see RUST_IMPLEMENTATION.md, steps 4–5).

use std::collections::{BinaryHeap, HashMap};

use crate::{
    map::Map,
    pathfinding::{AutoGrowState, DIRECTIONS, State},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Empire {
    pub id: u32,
    pub color: u32,
    pub size: u32,
    pub cap_index: usize,
    /// Movement cost per terrain type (fixed-size array: no allocation, cache friendly).
    pub costs: [u32; 8],
}

impl Empire {
    pub fn new(id: u32, color: u32, size: u32, costs: [u32; 8], cap_index: usize) -> Empire {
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
    empires: HashMap<u32, Empire>,
}

impl World {
    pub fn new(map_str: &str, resource_str: Option<&str>) -> World {
        World::from_map(Map::parse(map_str, resource_str))
    }

    pub fn from_map(map: Map) -> World {
        let size = map.len();
        World {
            map,
            owners: vec![0; size],
            dist_vector: vec![u32::MAX; size],
            empires: HashMap::new(),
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

    /// Places an empire's capital at `(x, y)` and claims `size` tiles around it.
    /// Returns `false` if the capital tile isn't liveable.
    pub fn add_empire(
        &mut self,
        x: usize,
        y: usize,
        empire_id: u32,
        color: u32,
        size: u32,
        settings: &[u32],
    ) -> bool {
        if settings.len() != 8 {
            panic!("Settings empire must have length 8");
        }

        let index = y * self.width() + x;
        if index < self.owners.len() {
            self.owners[index] = empire_id;
            self.dist_vector[index] = 0;
        }

        if !self.map.tiles[index].is_liveable() {
            return false;
        }

        let mut costs: [u32; 8] = [99999; 8];
        for (i, &cost) in settings.iter().enumerate() {
            costs[i] = cost;
        }

        self.empires
            .insert(empire_id, Empire::new(empire_id, color, size, costs, index));
        self.calc_territory(index, empire_id, size);
        true
    }

    pub fn set_empire_color(&mut self, empire_id: u32, color: u32) {
        if let Some(empire) = self.empires.get_mut(&empire_id) {
            empire.color = color;
        }
    }

    pub fn set_empire_settings(&mut self, empire_id: u32, settings: &[u32]) {
        if settings.len() != 8 {
            panic!("Settings vector must have length 8");
        }
        let mut costs = [999; 8];
        for (i, &cost) in settings.iter().enumerate() {
            costs[i] = cost;
        }
        if let Some(empire) = self.empires.get_mut(&empire_id) {
            empire.costs = costs;
        }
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

    /// Dijkstra from the capital, claiming up to `n` liveable tiles in order of path cost.
    fn calc_territory(&mut self, start_index: usize, empire_id: u32, n: u32) {
        let width = self.width();
        let height = self.height();
        let costs = self.empires.get(&empire_id).expect("Empire ID is wrong").costs;

        let mut pq = BinaryHeap::<State>::new();
        let mut dist_local = vec![u32::MAX; width * height];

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
            if cost > self.dist_vector[index] {
                continue;
            }

            if self.map.tiles[index].is_liveable() {
                self.owners[index] = empire_id;
                self.dist_vector[index] = cost;
                claimed_count += 1;
            }

            let x = (index % width) as i32;
            let y = (index / width) as i32;
            let current_terrain = self.map.tiles[index];

            for (dx, dy) in DIRECTIONS {
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || nx >= width as i32 || ny < 0 || ny >= height as i32 {
                    continue;
                }

                let neib_idx = (ny as usize * width) + (nx as usize);
                let neib_terrain = self.map.tiles[neib_idx];

                let move_cost = costs[neib_terrain as usize];
                let is_transition = current_terrain.is_watery() != neib_terrain.is_watery();
                let penalty = if is_transition { costs[1] * 3 } else { 0 };
                let new_cost = cost + move_cost + penalty;

                if new_cost >= self.dist_vector[neib_idx] {
                    continue;
                }
                if new_cost < dist_local[neib_idx] {
                    dist_local[neib_idx] = new_cost;
                    pq.push(State { cost: new_cost, index: neib_idx });
                }
            }
        }
    }

    /// Grows every empire by up to `size` tiles at once, from their current borders.
    /// With `use_resources`, valuable tiles are preferred: priority = cost / (1 + resource value).
    pub fn auto_grow(&mut self, size: u32, use_resources: bool) {
        let width = self.width();
        let height = self.height();

        let mut pq = BinaryHeap::new();
        let mut grow_counts: HashMap<u32, u32> = HashMap::new();

        // Seed the queue with every neutral tile bordering an owned tile.
        for index in 0..(width * height) {
            let owner = self.owners[index];
            if owner == 0 {
                continue;
            }
            let Some(empire) = self.empires.get(&owner) else {
                continue;
            };
            let costs = empire.costs;
            let x = (index % width) as i32;
            let y = (index / width) as i32;
            let current_true_dist = self.dist_vector[index];

            for (dx, dy) in DIRECTIONS {
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || nx >= width as i32 || ny < 0 || ny >= height as i32 {
                    continue;
                }

                let neib_idx = (ny as usize * width) + (nx as usize);
                if self.owners[neib_idx] != 0 {
                    continue;
                }

                let neib_terrain = self.map.tiles[neib_idx];
                let move_cost = costs[neib_terrain as usize];
                let current_terrain = self.map.tiles[index];
                let is_transition = current_terrain.is_watery() != neib_terrain.is_watery();
                let penalty = if is_transition { costs[1] * 3 } else { 0 };

                let new_true_cost = current_true_dist
                    .saturating_add(move_cost)
                    .saturating_add(penalty);
                let sort_cost = self.sort_cost(neib_idx, new_true_cost, use_resources);

                pq.push(AutoGrowState {
                    sort_cost,
                    true_cost: new_true_cost,
                    index: neib_idx,
                    empire_id: owner,
                });
            }
        }

        let mut local_dist = vec![u32::MAX; width * height];

        // Expansion loop
        while let Some(AutoGrowState { true_cost, index, empire_id, .. }) = pq.pop() {
            if self.owners[index] != 0 {
                continue;
            }
            if true_cost > local_dist[index] {
                continue;
            }

            let current_growth = grow_counts.entry(empire_id).or_insert(0);
            if *current_growth >= size {
                continue;
            }

            if self.map.tiles[index].is_liveable() {
                self.owners[index] = empire_id;
                self.dist_vector[index] = true_cost;
                local_dist[index] = true_cost;
                *current_growth += 1;
            }

            let costs = self.empires.get(&empire_id).unwrap().costs;
            let x = (index % width) as i32;
            let y = (index / width) as i32;
            let current_terrain = self.map.tiles[index];

            for (dx, dy) in DIRECTIONS {
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || nx >= width as i32 || ny < 0 || ny >= height as i32 {
                    continue;
                }

                let neib_idx = (ny as usize * width) + (nx as usize);
                if self.owners[neib_idx] != 0 {
                    continue;
                }

                let neib_terrain = self.map.tiles[neib_idx];
                let move_cost = costs[neib_terrain as usize];
                let is_transition = current_terrain.is_watery() != neib_terrain.is_watery();
                let penalty = if is_transition { costs[1] * 3 } else { 0 };

                let new_true_cost = true_cost.saturating_add(move_cost).saturating_add(penalty);
                let new_sort_cost = self.sort_cost(neib_idx, new_true_cost, use_resources);

                if new_true_cost < local_dist[neib_idx] {
                    local_dist[neib_idx] = new_true_cost;
                    pq.push(AutoGrowState {
                        sort_cost: new_sort_cost,
                        true_cost: new_true_cost,
                        index: neib_idx,
                        empire_id,
                    });
                }
            }
        }
    }

    fn sort_cost(&self, index: usize, true_cost: u32, use_resources: bool) -> u32 {
        if use_resources {
            true_cost / (1 + self.map.resources[index].value())
        } else {
            true_cost
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COSTS: [u32; 8] = [999, 25, 10, 15, 80, 60, 20, 100];

    fn owned_by(world: &World, id: u32) -> usize {
        world.owners().iter().filter(|&&o| o == id).count()
    }

    #[test]
    fn add_empire_claims_requested_size() {
        let mut world = World::new("PPPPP\nPPPPP\nPPPPP", None);
        assert!(world.add_empire(2, 1, 1, 0xFF0000FF, 5, &COSTS));
        assert_eq!(owned_by(&world, 1), 5);
        assert_eq!(world.owners()[7], 1); // capital
    }

    #[test]
    fn add_empire_rejects_water_capital() {
        let mut world = World::new("WP", None);
        assert!(!world.add_empire(0, 0, 1, 0, 3, &COSTS));
        assert!(world.empire(1).is_none());
    }

    #[test]
    fn delete_empire_releases_tiles() {
        let mut world = World::new("PPPP", None);
        world.add_empire(0, 0, 1, 0, 4, &COSTS);
        world.delete_empire(1);
        assert_eq!(owned_by(&world, 1), 0);
        assert!(world.empire(1).is_none());
    }

    #[test]
    fn auto_grow_respects_size_per_empire() {
        let mut world = World::new("PPPPPPPPPP", None);
        world.add_empire(0, 0, 1, 0, 1, &COSTS);
        world.add_empire(9, 0, 2, 0, 1, &COSTS);
        world.auto_grow(2, false);
        assert_eq!(owned_by(&world, 1), 3);
        assert_eq!(owned_by(&world, 2), 3);
    }

    #[test]
    fn auto_grow_prefers_resources_when_enabled() {
        // From the capital at x=1, both neighbours cost the same; the gold tile wins the single slot.
        let mut world = World::new("PPP", Some("..g"));
        world.add_empire(1, 0, 1, 0, 1, &COSTS);
        world.auto_grow(1, true);
        assert_eq!(world.owners(), &[0, 1, 1]);
    }
}

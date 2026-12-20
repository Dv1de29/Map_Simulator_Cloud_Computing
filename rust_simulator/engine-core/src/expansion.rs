//! Simultaneous expansion: every `Expand` order (and every new capital's free starting claim)
//! of a turn runs at the same time, and contested tiles go to whoever reaches them first.
//!
//! Each request is an *agent* with a gold budget. Agents take turns claiming one tile each; the
//! next agent to act is always the one that has spent the least so far (ties: initiative order,
//! then submission order). So "first" means "cheapest to reach", and nobody wins a contested tile
//! just by being processed first.
//!
//! An agent grows from its empire's territory as it was at the start of the phase. It claims
//! candidates in order of `f = g + h`, where `g` is the path cost from that territory and `h` is
//! a lower bound on the remaining cost to the target (Manhattan distance × cheapest terrain).
//! The cheapest path toward the target is claimed first, then the area around it widens.
//! Without a target (`h = 0`) it grows as an even blob.
//!
//! Water is crossed but never claimed: the cost of crossing is paid when the next land tile is
//! claimed. Only neutral tiles are claimed (conquest comes with war).
//!
//! How much a claim costs in gold is decided by `rules::expansion_price`. A new capital's
//! starting claim is free and limited by path cost instead (`Limit::Radius`).

use std::{cmp::Reverse, collections::BinaryHeap, collections::BTreeMap};

use crate::{
    cost::{CostTable, step_cost},
    order::Event,
    rules::expansion_price,
    state::{GameState, Seat},
    terrain::Terrain,
};

/// One expansion to run this turn.
#[derive(Clone, Debug)]
pub(crate) struct Request {
    pub seat: Seat,
    pub target: Option<usize>,
    pub limit: Limit,
}

/// How far a request may go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Limit {
    /// Spend up to this much gold; each claim is priced by `rules::expansion_price`.
    Gold(u32),
    /// Claim every reachable tile within this path cost, for free (a new capital's start area).
    Radius(u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub spent: u32,
    pub claimed: u32,
}

/// Heap entry, popped lowest first: `(f, tile, pay, g, dist)`.
/// `pay` is the path cost since the last owned tile; `dist` is the absolute distance stored in
/// the state for the tile once claimed.
type Candidate = Reverse<(u64, u32, u32, u64, u32)>;

struct Agent {
    seat: Seat,
    target: Option<(usize, usize)>,
    limit: Limit,
    costs: CostTable,
    min_cost: u64,
    spent: u32,
    /// Ordering key between agents: gold spent, or for radius claims the path cost reached.
    progress: u64,
    claimed: u32,
    heap: BinaryHeap<Candidate>,
    /// Best `g` seen for each water tile crossed, so crossings aren't repeated.
    water_seen: BTreeMap<usize, u64>,
    done: bool,
}

/// Runs all requests together, claiming tiles in `state` and appending `TileClaimed` events in
/// claim order. `rank[seat]` is the seat's initiative this turn (lower acts first on ties).
/// Returns one outcome per request.
pub(crate) fn run(
    state: &mut GameState,
    requests: &[Request],
    rank: &[u32],
    events: &mut Vec<Event>,
) -> Vec<Outcome> {
    let width = state.map().width();
    let owned = owned_tiles_by_seat(state);

    let mut agents: Vec<Agent> = requests
        .iter()
        .map(|r| {
            let costs = *state.empire(r.seat).expect("seat checked by caller").effective_costs();
            let min_cost = Terrain::ALL
                .iter()
                .filter(|&&t| t != Terrain::Unknown)
                .map(|&t| u64::from(costs.get(t)))
                .min()
                .unwrap_or(0);
            let mut agent = Agent {
                seat: r.seat,
                target: r.target.map(|t| (t % width, t / width)),
                limit: r.limit,
                costs,
                min_cost,
                spent: 0,
                progress: 0,
                claimed: 0,
                heap: BinaryHeap::new(),
                water_seen: BTreeMap::new(),
                done: false,
            };
            for &tile in &owned[r.seat as usize] {
                agent.push_neighbors(state, tile, 0, 0, state.dist(tile));
            }
            agent
        })
        .collect();

    while let Some(i) = next_agent(&agents, rank) {
        agents[i].claim_next(state, events);
    }

    agents.iter().map(|a| Outcome { spent: a.spent, claimed: a.claimed }).collect()
}

/// The agent that acts next: least progress, then initiative, then submission order.
fn next_agent(agents: &[Agent], rank: &[u32]) -> Option<usize> {
    agents
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.done)
        .min_by_key(|(i, a)| (a.progress, rank[a.seat as usize], *i))
        .map(|(i, _)| i)
}

fn owned_tiles_by_seat(state: &GameState) -> Vec<Vec<usize>> {
    let mut owned = vec![Vec::new(); state.player_count()];
    for tile in 0..state.map().len() {
        if let Some(seat) = state.owner(tile) {
            owned[seat as usize].push(tile);
        }
    }
    owned
}

impl Agent {
    /// Gold to claim a tile reached with `pay` path cost since owned land, or `None` if this
    /// agent can't afford it / it's out of range.
    fn price(&self, state: &GameState, g: u64, pay: u32) -> Option<u32> {
        match self.limit {
            Limit::Gold(budget) => {
                let price = expansion_price(&state.settings().rules, pay);
                (price <= budget - self.spent).then_some(price)
            }
            Limit::Radius(radius) => (g <= u64::from(radius)).then_some(0),
        }
    }

    fn heuristic(&self, width: usize, tile: usize) -> u64 {
        match self.target {
            Some((tx, ty)) => {
                let (x, y) = (tile % width, tile / width);
                (x.abs_diff(tx) + y.abs_diff(ty)) as u64 * self.min_cost
            }
            None => 0,
        }
    }

    /// Queues the unowned neighbours of `from`, reached with path cost `g` and `pay` so far.
    fn push_neighbors(&mut self, state: &GameState, from: usize, g: u64, pay: u32, dist: u32) {
        let map = state.map();
        let width = map.width();
        let from_terrain = map.terrain(from);
        for to in map.neighbors(from) {
            if state.owner(to).is_some() {
                continue;
            }
            let Some(step) = step_cost(from_terrain, map.terrain(to), &self.costs) else {
                continue;
            };
            let pay = pay.saturating_add(step);
            let g = g + u64::from(step);
            if self.price(state, g, pay).is_none() {
                continue;
            }
            let f = g + self.heuristic(width, to);
            self.heap.push(Reverse((f, to as u32, pay, g, dist.saturating_add(step))));
        }
    }

    /// Pops candidates until one tile is claimed or nothing affordable is left.
    fn claim_next(&mut self, state: &mut GameState, events: &mut Vec<Event>) {
        while let Some(Reverse((_, tile, pay, g, dist))) = self.heap.pop() {
            let tile = tile as usize;
            if state.owner(tile).is_some() {
                continue;
            }
            if !state.map().terrain(tile).is_liveable() {
                // Water: cross it without claiming.
                if self.water_seen.get(&tile).is_some_and(|&seen| seen <= g) {
                    continue;
                }
                self.water_seen.insert(tile, g);
                self.push_neighbors(state, tile, g, pay, dist);
                continue;
            }
            let Some(price) = self.price(state, g, pay) else {
                continue;
            };
            state.set_owner(tile, Some(self.seat), dist);
            self.spent += price;
            self.progress = match self.limit {
                Limit::Gold(_) => u64::from(self.spent),
                Limit::Radius(_) => g,
            };
            self.claimed += 1;
            events.push(Event::TileClaimed { seat: self.seat, tile: tile as u32 });
            self.push_neighbors(state, tile, g, 0, dist);
            return;
        }
        self.done = true;
    }
}

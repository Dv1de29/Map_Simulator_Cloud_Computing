//! Simultaneous expansion: every `Expand` order (and every new capital's free starting claim)
//! of a turn runs at the same time, and contested tiles go to whoever reaches them first.
//!
//! Each request is an *agent* with a gold budget. Agents take turns claiming one tile each; the
//! next agent to act is always the one that has spent the least so far (ties: initiative order,
//! then submission order). So "first" means "cheapest to reach", and nobody wins a contested tile
//! just by being processed first.
//!
//! An agent grows from its start tiles (an `Expand`: the empire's Attack border parts; a new
//! capital: the capital tile), claiming the cheapest unowned tile by path cost each time, until
//! its budget is spent or nothing more can be reached. It may spread in any direction, including
//! along the rest of the empire's border.
//!
//! Water is crossed but never claimed: the cost of crossing is paid when the next land tile is
//! claimed. Only neutral tiles are claimed (conquest comes with war).
//!
//! A claim costs gold (`rules::expansion_price`) **and** army (`rules::expansion_army_price`),
//! both from the path cost; an `Expand` stops when either runs out. A new capital's starting
//! claim is free and limited by path cost (`Limit::Radius`) or by a number of tiles, claimed
//! cheapest first (`Limit::Tiles`).

use std::{cmp::Reverse, collections::BinaryHeap, collections::BTreeMap};

use crate::{
    cost::{CostTable, step_cost},
    order::Event,
    rules::{expansion_army_price, expansion_price},
    state::{GameState, Seat},
};

/// One expansion to run this turn.
#[derive(Clone, Debug)]
pub(crate) struct Request {
    pub seat: Seat,
    /// Owned tiles to grow from.
    pub from: Vec<usize>,
    pub limit: Limit,
}

/// How far a request may go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Limit {
    /// Spend up to this much gold and army; each claim is priced by `rules::expansion_price`
    /// and `rules::expansion_army_price`.
    Spend { gold: u32, army: u32 },
    /// Claim every reachable tile within this path cost, for free (a new capital's start area).
    Radius(u32),
    /// Claim this many tiles, cheapest first, for free (a new capital's chosen start size).
    Tiles(u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub spent: u32,
    pub army_spent: u32,
    pub claimed: u32,
}

/// Heap entry, popped lowest first: `(g, tile, pay, dist)`.
/// `g` is the path cost from the start tiles (claim priority), `pay` the path cost since the last
/// owned tile, and `dist` the absolute distance stored in the state once the tile is claimed.
type Candidate = Reverse<(u64, u32, u32, u32)>;

struct Agent {
    seat: Seat,
    limit: Limit,
    costs: CostTable,
    spent: u32,
    army_spent: u32,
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
    let mut agents: Vec<Agent> = requests
        .iter()
        .map(|r| {
            let costs = *state.empire(r.seat).expect("seat checked by caller").effective_costs();
            let mut agent = Agent {
                seat: r.seat,
                limit: r.limit,
                costs,
                spent: 0,
                army_spent: 0,
                progress: 0,
                claimed: 0,
                heap: BinaryHeap::new(),
                water_seen: BTreeMap::new(),
                done: false,
            };
            for &tile in &r.from {
                agent.push_neighbors(state, tile, 0, 0, state.dist(tile));
            }
            agent
        })
        .collect();

    while let Some(i) = next_agent(&agents, rank) {
        agents[i].claim_next(state, events);
    }

    agents
        .iter()
        .map(|a| Outcome { spent: a.spent, army_spent: a.army_spent, claimed: a.claimed })
        .collect()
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

impl Agent {
    /// `(gold, army)` to claim a tile reached with `pay` path cost since owned land, or `None`
    /// if this agent can't afford it / it's out of range.
    fn price(&self, state: &GameState, g: u64, pay: u32) -> Option<(u32, u32)> {
        match self.limit {
            Limit::Spend { gold, army } => {
                let rules = &state.settings().rules;
                let price = (expansion_price(rules, pay), expansion_army_price(rules, pay));
                (price.0 <= gold - self.spent && price.1 <= army - self.army_spent).then_some(price)
            }
            Limit::Radius(radius) => (g <= u64::from(radius)).then_some((0, 0)),
            Limit::Tiles(tiles) => (self.claimed < tiles).then_some((0, 0)),
        }
    }

    /// Queues the unowned neighbours of `from`, reached with path cost `g` and `pay` since owned
    /// land.
    fn push_neighbors(&mut self, state: &GameState, from: usize, g: u64, pay: u32, dist: u32) {
        let map = state.map();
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
            self.heap.push(Reverse((g, to as u32, pay, dist.saturating_add(step))));
        }
    }

    /// Pops candidates until one tile is claimed or nothing affordable is left.
    fn claim_next(&mut self, state: &mut GameState, events: &mut Vec<Event>) {
        while let Some(Reverse((g, tile, pay, dist))) = self.heap.pop() {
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
            let Some((price, army)) = self.price(state, g, pay) else {
                continue;
            };
            state.set_owner(tile, Some(self.seat), dist);
            self.spent += price;
            self.army_spent += army;
            self.progress = match self.limit {
                Limit::Spend { .. } => u64::from(self.spent),
                Limit::Radius(_) | Limit::Tiles(_) => g,
            };
            self.claimed += 1;
            events.push(Event::TileClaimed { seat: self.seat, tile: tile as u32 });
            self.push_neighbors(state, tile, g, 0, dist);
            return;
        }
        self.done = true;
    }
}

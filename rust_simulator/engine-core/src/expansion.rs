//! Simultaneous expansion: every `Expand` order (and every new capital's free starting claim)
//! of a turn runs at the same time, and contested tiles go to whoever reaches them first.
//!
//! Each request is an *agent* with a gold budget. Agents take turns claiming one tile each; the
//! next agent to act is always the one that has spent the least so far (ties: initiative order,
//! then submission order). So "first" means "cheapest to reach", and nobody wins a contested tile
//! just by being processed first.
//!
//! An agent grows from its empire's territory as it was at the start of the phase. It claims
//! candidates in order of a *direction-weighted* path cost: each step's terrain cost is multiplied
//! by a factor that depends only on whether the step moves toward or away from the target
//! ("direction discount"):
//!
//! ```text
//! factor = 1 + pull × Δ      Δ = change in straight-line distance to the target, in [-1, 1]
//! ```
//!
//! With `pull` = 50%: a step straight toward the target counts ×0.5, sideways ×1, away ×1.5, so on
//! even terrain the claimed area reaches 3× farther toward the target than away from it. Because
//! the factor multiplies the empire's own costs, scaling all of an empire's costs scales every
//! priority equally: the shape doesn't depend on the slider values, only on the relative terrain
//! costs (which is what the sliders are for). Gold is always charged at the real terrain cost.
//! Without a target (a capital's start area) every factor is 1 and it grows as an even blob.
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

/// Heap entry, popped lowest first: `(w, tile, pay, g, dist)`.
/// `w` is the direction-weighted path cost (claim priority), `g` the plain path cost from the
/// territory, `pay` the path cost since the last owned tile, and `dist` the absolute distance
/// stored in the state once the tile is claimed.
type Candidate = Reverse<(u64, u32, u32, u64, u32)>;

/// Fixed-point scale for distances: 1 tile = `DIST_SCALE` units.
const DIST_SCALE: u64 = 1024;
/// A direction factor of 1.0 in fixed point (`DIST_SCALE` × 100 %).
const FACTOR_ONE: i64 = (DIST_SCALE * 100) as i64;

struct Agent {
    seat: Seat,
    target: Option<(usize, usize)>,
    limit: Limit,
    costs: CostTable,
    /// `rules.expansion_pull_pct`; 0 when there is no target.
    pull_pct: i64,
    spent: u32,
    /// Ordering key between agents: gold spent, or for radius claims the path cost reached.
    progress: u64,
    claimed: u32,
    heap: BinaryHeap<Candidate>,
    /// Best `w` seen for each water tile crossed, so crossings aren't repeated.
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
    let pull_pct = i64::from(state.settings().rules.expansion_pull_pct);

    let mut agents: Vec<Agent> = requests
        .iter()
        .map(|r| {
            let costs = *state.empire(r.seat).expect("seat checked by caller").effective_costs();
            let mut agent = Agent {
                seat: r.seat,
                target: r.target.map(|t| (t % width, t / width)),
                limit: r.limit,
                costs,
                pull_pct: if r.target.is_some() { pull_pct } else { 0 },
                spent: 0,
                progress: 0,
                claimed: 0,
                heap: BinaryHeap::new(),
                water_seen: BTreeMap::new(),
                done: false,
            };
            for &tile in &owned[r.seat as usize] {
                agent.push_neighbors(state, tile, 0, 0, 0, state.dist(tile));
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

    /// Straight-line distance from `tile` to the target in `1 / DIST_SCALE` tiles (0 if none).
    fn target_distance(&self, width: usize, tile: usize) -> i64 {
        let Some((tx, ty)) = self.target else { return 0 };
        let dx = (tile % width).abs_diff(tx) as u64 * DIST_SCALE;
        let dy = (tile / width).abs_diff(ty) as u64 * DIST_SCALE;
        (dx * dx + dy * dy).isqrt() as i64
    }

    /// Claim priority of one step of path cost `step` from `from` to `to`:
    /// `step × (1 + pull × Δ)` in fixed point. Always positive, since `pull <= 90%` and `|Δ| <= 1`.
    fn weighted_step(&self, width: usize, from: usize, to: usize, step: u32) -> u64 {
        let delta = self.target_distance(width, to) - self.target_distance(width, from);
        let factor = FACTOR_ONE + self.pull_pct * delta;
        u64::from(step) * factor.max(1) as u64
    }

    /// Queues the unowned neighbours of `from`, reached with weighted cost `w`, path cost `g` and
    /// `pay` since owned land.
    fn push_neighbors(&mut self, state: &GameState, from: usize, w: u64, g: u64, pay: u32, dist: u32) {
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
            let w = w.saturating_add(self.weighted_step(width, from, to, step));
            self.heap.push(Reverse((w, to as u32, pay, g, dist.saturating_add(step))));
        }
    }

    /// Pops candidates until one tile is claimed or nothing affordable is left.
    fn claim_next(&mut self, state: &mut GameState, events: &mut Vec<Event>) {
        while let Some(Reverse((w, tile, pay, g, dist))) = self.heap.pop() {
            let tile = tile as usize;
            if state.owner(tile).is_some() {
                continue;
            }
            if !state.map().terrain(tile).is_liveable() {
                // Water: cross it without claiming.
                if self.water_seen.get(&tile).is_some_and(|&seen| seen <= w) {
                    continue;
                }
                self.water_seen.insert(tile, w);
                self.push_neighbors(state, tile, w, g, pay, dist);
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
            self.push_neighbors(state, tile, w, g, 0, dist);
            return;
        }
        self.done = true;
    }
}

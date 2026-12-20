//! Computer-controlled empires.
//!
//! [`plan_orders`] returns a bot's orders for the turn, using the same [`Order`]s a person sends,
//! so turn resolution doesn't know or care who controls a seat. The bot is deliberately simple:
//! it makes **reasonable, randomised** choices, not the best ones. It sees the whole map.
//!
//! Each turn, one "Balanced" bot:
//! 1. **Capital** (if it has none): samples random free land tiles and takes one with plenty of
//!    neutral land around it and no empire close by.
//! 2. **City** (sometimes): if it can afford a city and still have gold to expand, builds one on
//!    a low-control tile of its territory.
//! 3. **Expansion**: marks 1–3 random stretches of its border that touch neutral land (or land
//!    of an enemy at war) as Attack, and expands with a random 50–100% of the gold left. At war,
//!    it sometimes marks a stretch facing the enemy as Hold.
//! 4. **Diplomacy**: rejects every alliance offer; accepts peace with a chance that grows with
//!    the length of the war; rarely offers peace; and very rarely declares war on a neighbour.
//!
//! Randomness comes from the game seed, the turn and the seat, so the same game always plays the
//! same way (and the golden-hash tests cover bots too).

use crate::{
    border::is_border,
    order::{Order, Stance},
    rules::{self, EconomySnapshot},
    state::{GameState, PendingChange, ProposalKind, Relation, Seat},
};

/// Tunable numbers for the Balanced bot.
mod tuning {
    /// Random tiles tried when looking for a capital, and how many valid ones are compared.
    pub const CAPITAL_SAMPLES: usize = 400;
    pub const CAPITAL_CANDIDATES: usize = 8;
    /// Radius (Chebyshev, tiles) checked around a capital candidate.
    pub const CAPITAL_LOOK_RADIUS: usize = 4;
    /// Chance (in %) to build a city on a turn it can afford one.
    pub const CITY_CHANCE_PCT: u64 = 35;
    /// It builds a city only if it keeps at least this many times the city cost in gold.
    pub const CITY_GOLD_MULTIPLE: u32 = 2;
    /// Owned tiles sampled when choosing a city spot (the lowest control wins).
    pub const CITY_SAMPLES: usize = 32;
    /// Attack border parts per turn, and tiles per part.
    pub const MAX_PARTS: u64 = 3;
    pub const PART_MIN_TILES: u64 = 6;
    pub const PART_MAX_TILES: u64 = 40;
    /// Share (in %) of the remaining gold spent on expansion.
    pub const EXPAND_MIN_PCT: u64 = 50;
    pub const EXPAND_MAX_PCT: u64 = 100;
    /// Chance (in %) per turn to declare war on a random neighbour at peace.
    pub const WAR_CHANCE_PCT: u64 = 2;
    /// Chance (in %) to accept peace: base + per turn of war, capped.
    pub const PEACE_ACCEPT_BASE_PCT: u64 = 10;
    pub const PEACE_ACCEPT_PER_TURN_PCT: u64 = 5;
    pub const PEACE_ACCEPT_MAX_PCT: u64 = 60;
    /// After this many turns of war, chance (in %) per turn to offer peace.
    pub const PEACE_OFFER_AFTER_TURNS: u32 = 5;
    pub const PEACE_OFFER_PCT: u64 = 3;
    /// Chance (in %) per turn at war to hold a stretch of border facing the enemy.
    pub const HOLD_CHANCE_PCT: u64 = 50;
}

/// Small deterministic random generator (SplitMix64).
struct Rng(u64);

impl Rng {
    fn for_turn(state: &GameState, seat: Seat) -> Rng {
        let mut rng = Rng(state.seed()
            ^ u64::from(state.turn()).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ u64::from(seat).wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
        rng.next(); // mix the seed in before the first real value
        rng
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `0..n` (`n > 0`).
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// Uniform in `lo..=hi`.
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo + 1)
    }

    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

/// The bot's orders for `seat` this turn. Empty for eliminated empires and finished games.
pub fn plan_orders(state: &GameState, seat: Seat) -> Vec<Order> {
    let Some(empire) = state.empire(seat) else { return Vec::new() };
    if empire.eliminated || state.is_over() {
        return Vec::new();
    }
    let mut rng = Rng::for_turn(state, seat);

    if empire.capital_city.is_none() {
        return choose_capital(state, seat, &mut rng)
            .map(|tile| vec![Order::PlaceCapital { tile: tile as u32 }])
            .unwrap_or_default();
    }

    // Gold and army collected this turn arrive before cities and expansion are paid for.
    let snapshot = &EconomySnapshot::collect(state)[seat as usize];
    let rules = &state.settings().rules;
    let mut gold = empire.treasury.saturating_add(rules::income(rules, snapshot));
    let army = empire.army.saturating_add(rules::army_income(rules, snapshot)).min(rules::army_cap(rules, snapshot));

    let mut orders = diplomacy_orders(state, seat, &mut rng);

    let city_cost = rules.city_cost;
    if gold >= city_cost.saturating_mul(tuning::CITY_GOLD_MULTIPLE) && rng.chance(tuning::CITY_CHANCE_PCT) {
        if let Some(tile) = choose_city(state, seat, &mut rng) {
            orders.push(Order::BuildCity { tile: tile as u32 });
            gold -= city_cost;
        }
    }

    if gold > 0 && army > 0 {
        let (attack, hold) = choose_border_parts(state, seat, &mut rng);
        for tiles in hold {
            orders.push(Order::SetBorder { tiles, stance: Stance::Hold });
        }
        if !attack.is_empty() {
            for tiles in attack {
                orders.push(Order::SetBorder { tiles, stance: Stance::Attack });
            }
            let pct = rng.range(tuning::EXPAND_MIN_PCT, tuning::EXPAND_MAX_PCT);
            let budget = (u64::from(gold) * pct / 100).max(1) as u32;
            orders.push(Order::Expand { budget });
        }
    }
    orders
}

/// A free land tile with lots of neutral land around it and no empire nearby, picked from random
/// samples (the best of the first few valid ones, with a random tie-break).
fn choose_capital(state: &GameState, seat: Seat, rng: &mut Rng) -> Option<usize> {
    let map = state.map();
    let (w, h) = (map.width(), map.height());
    let r = tuning::CAPITAL_LOOK_RADIUS;
    let mut best: Option<(u64, usize)> = None;
    let mut found = 0;
    for _ in 0..tuning::CAPITAL_SAMPLES {
        let tile = rng.below(map.len() as u64) as usize;
        if rules::can_place_capital(state, seat, tile).is_err() {
            continue;
        }
        let (x, y) = (tile % w, tile / w);
        // Neutral land nearby counts; any owned tile nearby rules the spot out.
        let mut score = 0u64;
        'area: for ny in y.saturating_sub(r)..=(y + r).min(h - 1) {
            for nx in x.saturating_sub(r)..=(x + r).min(w - 1) {
                let t = ny * w + nx;
                if state.owner(t).is_some() {
                    score = 0;
                    break 'area;
                }
                if map.terrain(t).is_liveable() {
                    score += 4;
                }
            }
        }
        let score = score + rng.below(4);
        if best.is_none_or(|(s, _)| score > s) {
            best = Some((score, tile));
        }
        found += 1;
        if found >= tuning::CAPITAL_CANDIDATES {
            break;
        }
    }
    best.map(|(_, tile)| tile)
}

/// One of the empire's tiles where a city may be built, preferring low control (where a city
/// raises income the most).
fn choose_city(state: &GameState, seat: Seat, rng: &mut Rng) -> Option<usize> {
    let owned: Vec<usize> = (0..state.map().len()).filter(|&t| state.owner(t) == Some(seat)).collect();
    if owned.is_empty() {
        return None;
    }
    let mut best: Option<(u8, usize)> = None;
    for _ in 0..tuning::CITY_SAMPLES {
        let tile = owned[rng.below(owned.len() as u64) as usize];
        if rules::city_build_cost(state, seat, tile).is_err() {
            continue;
        }
        let control = state.control(tile);
        if best.is_none_or(|(c, _)| control < c) {
            best = Some((control, tile));
        }
    }
    best.map(|(_, tile)| tile)
}

/// Answers proposals, sometimes offers peace, and rarely declares war on a neighbour.
fn diplomacy_orders(state: &GameState, seat: Seat, rng: &mut Rng) -> Vec<Order> {
    let turn = state.turn();
    let mut orders = Vec::new();
    for p in state.proposals().iter().filter(|p| p.to == seat && p.turn < turn) {
        let accept = match p.kind {
            ProposalKind::Alliance => false,
            ProposalKind::Peace => {
                let war_turns = u64::from(turn.saturating_sub(state.pair(seat, p.from).war_since));
                let pct = (tuning::PEACE_ACCEPT_BASE_PCT + war_turns * tuning::PEACE_ACCEPT_PER_TURN_PCT)
                    .min(tuning::PEACE_ACCEPT_MAX_PCT);
                rng.chance(pct)
            }
        };
        orders.push(Order::RespondProposal { proposal: p.id, accept });
    }

    let others = 0..state.player_count() as Seat;
    for other in others.clone().filter(|&o| o != seat && state.relation(seat, o) == Relation::War) {
        let long_war = turn.saturating_sub(state.pair(seat, other).war_since) >= tuning::PEACE_OFFER_AFTER_TURNS;
        let open = state.proposals().iter().any(|p| {
            p.kind == ProposalKind::Peace && ((p.from == seat && p.to == other) || (p.from == other && p.to == seat))
        });
        if long_war && !open && rng.chance(tuning::PEACE_OFFER_PCT) {
            orders.push(Order::ProposePeace { target: other });
        }
    }

    if rng.chance(tuning::WAR_CHANCE_PCT) {
        let neighbours = neighbours(state, seat);
        let targets: Vec<Seat> = neighbours
            .into_iter()
            .filter(|&o| {
                state.relation(seat, o) == Relation::Peace
                    && turn >= state.pair(seat, o).truce_until
                    && !state.pending_changes().iter().any(|c| {
                        matches!(*c, PendingChange::War { by, target }
                            if (by == seat && target == o) || (by == o && target == seat))
                    })
            })
            .collect();
        if !targets.is_empty() {
            let target = targets[rng.below(targets.len() as u64) as usize];
            orders.push(Order::DeclareWar { target });
        }
    }
    orders
}

/// Living empires whose land touches `seat`'s land.
fn neighbours(state: &GameState, seat: Seat) -> Vec<Seat> {
    let map = state.map();
    let mut found = vec![false; state.player_count()];
    for t in (0..map.len()).filter(|&t| is_border(state, seat, t)) {
        for n in map.neighbors(t) {
            if let Some(o) = state.owner(n) {
                if o != seat {
                    found[o as usize] = true;
                }
            }
        }
    }
    (0..state.player_count() as Seat)
        .filter(|&o| found[o as usize] && state.empire(o).is_some_and(|e| !e.eliminated))
        .collect()
}

/// Attack parts: 1–3 random stretches of border touching neutral land or an enemy at war (or,
/// if none does, any border, e.g. a coast to cross). Hold parts: sometimes one stretch facing an
/// enemy. Each stretch is grown from a random tile over neighbouring tiles of its pool.
fn choose_border_parts(state: &GameState, seat: Seat, rng: &mut Rng) -> (Vec<Vec<u32>>, Vec<Vec<u32>>) {
    let map = state.map();
    let enemy = |o: Seat| o != seat && state.relation(seat, o) == Relation::War;
    let border: Vec<usize> = (0..map.len()).filter(|&t| is_border(state, seat, t)).collect();
    let faces_enemy = |t: usize| map.neighbors(t).any(|n| state.owner(n).is_some_and(enemy));
    let touches_land = |t: usize| map.neighbors(t).any(|n| state.owner(n).is_none() && map.terrain(n).is_liveable());
    let frontier: Vec<usize> = border.iter().copied().filter(|&t| touches_land(t) || faces_enemy(t)).collect();
    let front: Vec<usize> = border.iter().copied().filter(|&t| faces_enemy(t)).collect();
    let mut used = vec![false; map.len()];

    let hold = if !front.is_empty() && rng.chance(tuning::HOLD_CHANCE_PCT) {
        stretches(state, &front, 1, &mut used, rng)
    } else {
        Vec::new()
    };
    let pool = if frontier.is_empty() { border } else { frontier };
    let count = rng.range(1, tuning::MAX_PARTS);
    let attack = stretches(state, &pool, count, &mut used, rng);
    (attack, hold)
}

/// Up to `count` stretches of tiles from `pool`, each grown breadth-first (8-connected) from a
/// random unused pool tile, 6–40 tiles long. Marks the tiles in `used`.
fn stretches(state: &GameState, pool: &[usize], count: u64, used: &mut [bool], rng: &mut Rng) -> Vec<Vec<u32>> {
    let map = state.map();
    if pool.is_empty() {
        return Vec::new();
    }
    let mut in_pool = vec![false; map.len()];
    for &t in pool {
        in_pool[t] = true;
    }
    let (w, h) = (map.width(), map.height());
    let mut parts = Vec::new();
    for _ in 0..count {
        let start = pool[rng.below(pool.len() as u64) as usize];
        if used[start] {
            continue;
        }
        let limit = rng.range(tuning::PART_MIN_TILES, tuning::PART_MAX_TILES) as usize;
        let mut part = vec![start];
        used[start] = true;
        let mut i = 0;
        while i < part.len() && part.len() < limit {
            let t = part[i];
            let (x, y) = (t % w, t / w);
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let n = ny * w + nx;
                    if in_pool[n] && !used[n] && part.len() < limit {
                        used[n] = true;
                        part.push(n);
                    }
                }
            }
            i += 1;
        }
        parts.push(part.into_iter().map(|t| t as u32).collect());
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cost::CostTable,
        map::Map,
        order::OrderReport,
        state::{GameSettings, PlayerSetup},
        turn::apply_turn,
    };

    const COSTS: CostTable = CostTable::new([999, 25, 10, 15, 80, 60, 20, 100]);

    /// A 60×40 map with a lake, a mountain band and a river.
    fn test_map() -> String {
        let (w, h) = (60, 40);
        let mut rows = Vec::new();
        for y in 0..h {
            let row: String = (0..w)
                .map(|x| match (x, y) {
                    (x, y) if (24..32).contains(&x) && (14..22).contains(&y) => 'W',
                    (x, _) if x == 44 => 'M',
                    (_, y) if y == 30 => 'R',
                    (x, y) if (x * 7 + y * 3) % 11 == 0 => 'F',
                    _ => 'P',
                })
                .collect();
            rows.push(row);
        }
        rows.join("\n")
    }

    fn bot_game(bots: usize, seed: u64) -> GameState {
        let mut settings = GameSettings::default_for(bots);
        settings.victory_percent = 100;
        let setups: Vec<PlayerSetup> =
            (0..bots).map(|i| PlayerSetup { color: i as u32, base_costs: COSTS, start_tiles: Some(20) }).collect();
        GameState::new(Map::parse(&test_map(), None).unwrap(), settings, &setups, seed).unwrap()
    }

    /// Plays `turns` turns with every seat a bot; returns the final state and every report.
    fn play_bots(mut state: GameState, turns: u32) -> (GameState, Vec<OrderReport>) {
        let mut reports = Vec::new();
        for _ in 0..turns {
            let orders: Vec<(Seat, Vec<Order>)> =
                (0..state.player_count() as Seat).map(|s| (s, plan_orders(&state, s))).collect();
            let out = apply_turn(&state, &orders).unwrap();
            reports.extend(out.reports);
            state = out.state;
        }
        (state, reports)
    }

    #[test]
    fn bots_place_capitals_and_grow_with_valid_orders() {
        let (state, reports) = play_bots(bot_game(4, 7), 15);
        let rejected: Vec<_> = reports.iter().filter(|r| r.result.is_err()).collect();
        assert!(rejected.is_empty(), "bots sent rejected orders: {rejected:?}");
        for empire in state.empires() {
            assert!(empire.capital_city.is_some(), "seat {} has no capital", empire.seat);
        }
        let owned = |seat: Seat| (0..state.map().len()).filter(|&t| state.owner(t) == Some(seat)).count();
        for seat in 0..4 {
            assert!(owned(seat) > 20, "seat {seat} didn't expand past its start: {}", owned(seat));
        }
        assert!(reports.iter().any(|r| matches!(r.result, Ok(crate::order::OrderEffect::CityBuilt { .. }))));
    }

    #[test]
    fn bots_are_repeatable_and_depend_on_the_seed() {
        let a = play_bots(bot_game(3, 11), 8).0.state_hash();
        let b = play_bots(bot_game(3, 11), 8).0.state_hash();
        let c = play_bots(bot_game(3, 12), 8).0.state_hash();
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn eliminated_or_finished_empires_do_nothing() {
        let mut state = bot_game(2, 1);
        state.empire_mut(1).eliminated = true;
        assert!(plan_orders(&state, 1).is_empty());
        assert!(!plan_orders(&state, 0).is_empty());
    }
}

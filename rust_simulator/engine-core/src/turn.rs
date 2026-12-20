//! Turn resolution: `apply_turn(state, orders) -> new state + reports + events`.
//!
//! Phases, in order (MULTYPLAYER.md §4; modifiers and upkeep come later):
//! 1. **Validate**: finished games and bad seats are errors; per-order limits are rejections.
//! 1b. **Diplomacy** (`diplomacy.rs`): last turn's declarations/accepted offers take effect, then
//!    this turn's `DeclareWar` / `Propose*` / `RespondProposal` orders (effective next turn).
//! 2. **Capitals**: `PlaceCapital` orders, in initiative order. Each new capital gets a free
//!    starting claim that runs in the expansion phase.
//! 3. **Borders**: `SetBorder` orders are checked against each empire's border; the Attack parts
//!    are what `Expand` grows from, Hold parts make those tiles dearer to capture.
//! 4. **Economy**: every empire collects `rules::income` gold and `rules::army_income` army
//!    (per-tile parts scaled by control); army above `rules::army_cap` is lost.
//! 5. **Build**: `BuildCity` orders, in initiative order, priced by `rules::city_build_cost`.
//! 6. **Expansion**: each empire's `Expand` (one per turn) and the starting claims run
//!    simultaneously (see `expansion.rs`). Budgets are capped by the gold left after building.
//!    Expansion captures tiles (and cities) of empires at war.
//! 6b. **Captures**: an empire that lost its capital moves it to its biggest remaining city; one
//!    with no city left is eliminated and its land becomes neutral.
//! 7. **Victory**: an alliance (or a lone empire) holding `victory_percent` of the land wins.
//!
//! The result depends only on the state and the orders: not on the order seats are passed in,
//! the platform, or timing. Initiative rotates each turn: seat `s` has rank `(s + turn) % players`,
//! lower acting first when two empires are otherwise tied.
//!
//! This file never prices anything itself: gold and city rules are in `rules.rs`.

use std::collections::BTreeMap;

use crate::{
    border::{MAX_BORDER_PART_TILES, is_border},
    diplomacy,
    error::EngineError,
    expansion::{self, Limit, Request},
    order::{Event, MAX_ORDERS_PER_TURN, Order, OrderEffect, OrderReport, Rejection, Stance},
    rules::{self, EconomySnapshot},
    state::{GameState, Seat},
};

/// Everything a resolved turn produces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnOutcome {
    pub state: GameState,
    /// One report per submitted order, sorted by seat then order index.
    pub reports: Vec<OrderReport>,
    /// What happened, in the order it happened.
    pub events: Vec<Event>,
}

type Results = Vec<Vec<Option<Result<OrderEffect, Rejection>>>>;

/// Resolves one turn. Seats that submit nothing simply pass.
pub fn apply_turn(state: &GameState, orders: &[(Seat, Vec<Order>)]) -> Result<TurnOutcome, EngineError> {
    if state.is_over() {
        return Err(EngineError::InvalidTurn("the game is over".into()));
    }
    let n = state.player_count();
    let mut by_seat: Vec<&[Order]> = vec![&[]; n];
    let mut seen = vec![false; n];
    for (seat, list) in orders {
        let s = *seat as usize;
        if s >= n {
            return Err(EngineError::InvalidTurn(format!("seat {seat} doesn't exist")));
        }
        if seen[s] {
            return Err(EngineError::InvalidTurn(format!("seat {seat} submitted twice")));
        }
        seen[s] = true;
        by_seat[s] = list;
    }

    let mut state = state.clone();
    let turn = state.turn();
    let rank: Vec<u32> = (0..n).map(|s| ((s as u64 + u64::from(turn)) % n as u64) as u32).collect();
    let mut seats_by_initiative: Vec<Seat> = (0..n as Seat).collect();
    seats_by_initiative.sort_by_key(|&s| rank[s as usize]);

    let mut results: Results = by_seat.iter().map(|list| vec![None; list.len()]).collect();
    let mut events = Vec::new();

    validate(&state, &by_seat, &mut results);
    diplomacy::resolve(&mut state, &by_seat, &seats_by_initiative, &mut results, &mut events);
    let starting_claims = place_capitals(&mut state, &by_seat, &seats_by_initiative, &mut results, &mut events);
    let (attack_borders, held) = set_borders(&state, &by_seat, &mut results);
    state.recompute_control(); // income depends on control
    collect_income(&mut state, &mut events);
    build_cities(&mut state, &by_seat, &seats_by_initiative, &mut results, &mut events);
    expand(&mut state, &by_seat, starting_claims, attack_borders, &held, &rank, &mut results, &mut events);
    resolve_captures(&mut state, &mut events);
    state.recompute_control(); // new tiles and cities
    check_victory(&mut state, &mut events);
    state.advance_turn();

    let reports = results
        .into_iter()
        .enumerate()
        .flat_map(|(seat, list)| {
            list.into_iter().enumerate().map(move |(index, result)| OrderReport {
                seat: seat as Seat,
                index: index as u32,
                result: result.expect("every order gets a result"),
            })
        })
        .collect();
    Ok(TurnOutcome { state, reports, events })
}

/// Share of the map's land owned by `seats` together, in percent (rounded down).
pub fn land_share(state: &GameState, seats: &[Seat]) -> u32 {
    let (total, owned) = land_counts(state);
    let mine: u64 = seats.iter().map(|&s| owned[s as usize]).sum();
    if total == 0 { 0 } else { (mine * 100 / total) as u32 }
}

// ---------------------------------------------------------------------------------- phases

fn validate(state: &GameState, by_seat: &[&[Order]], results: &mut Results) {
    for (seat, list) in by_seat.iter().enumerate() {
        let eliminated = state.empires()[seat].eliminated;
        for index in 0..list.len() {
            if eliminated {
                results[seat][index] = Some(Err(Rejection::Eliminated));
            } else if index >= MAX_ORDERS_PER_TURN {
                results[seat][index] = Some(Err(Rejection::TooManyOrders));
            }
        }
    }
}

fn place_capitals(
    state: &mut GameState,
    by_seat: &[&[Order]],
    seats_by_initiative: &[Seat],
    results: &mut Results,
    events: &mut Vec<Event>,
) -> Vec<Request> {
    let mut claims = Vec::new();
    for &seat in seats_by_initiative {
        for (index, order) in by_seat[seat as usize].iter().enumerate() {
            let Order::PlaceCapital { tile } = *order else { continue };
            if results[seat as usize][index].is_some() {
                continue;
            }
            let outcome = rules::can_place_capital(state, seat, tile as usize).map(|()| {
                state.set_owner(tile as usize, Some(seat), 0);
                let city = state.add_city(tile, seat, 1);
                state.empire_mut(seat).capital_city = Some(city);
                events.push(Event::CapitalPlaced { seat, tile, city });
                claims.push(Request {
                    seat,
                    from: vec![tile as usize],
                    limit: match state.empire(seat).and_then(|e| e.start_tiles) {
                        // The capital tile itself counts as one of the starting tiles.
                        Some(tiles) => Limit::Tiles(tiles.saturating_sub(1)),
                        None => Limit::Radius(state.settings().rules.capital_claim_budget),
                    },
                });
                OrderEffect::CapitalPlaced { city }
            });
            results[seat as usize][index] = Some(outcome);
        }
    }

    // Everything else needs a capital.
    for (seat, list) in by_seat.iter().enumerate() {
        if state.empires()[seat].capital_city.is_none() {
            for index in 0..list.len() {
                results[seat][index].get_or_insert(Err(Rejection::NoCapital));
            }
        }
    }
    claims
}

/// Checks the `SetBorder` orders; returns each seat's Attack tiles (sorted, no duplicates).
/// Returns each seat's Attack tiles, and which tiles their owners hold (Hold stance) this turn.
fn set_borders(state: &GameState, by_seat: &[&[Order]], results: &mut Results) -> (Vec<Vec<usize>>, Vec<bool>) {
    let mut attack = vec![Vec::new(); by_seat.len()];
    let mut held = vec![false; state.map().len()];
    for (seat, list) in by_seat.iter().enumerate() {
        for (index, order) in list.iter().enumerate() {
            let Order::SetBorder { tiles, stance } = order else { continue };
            if results[seat][index].is_some() {
                continue;
            }
            let outcome = if tiles.is_empty() || tiles.len() > MAX_BORDER_PART_TILES {
                Err(Rejection::BadBorderSize)
            } else if let Some(&tile) = tiles.iter().find(|&&t| !is_border(state, seat as Seat, t as usize)) {
                Err(Rejection::NotBorderTile { tile })
            } else {
                match stance {
                    Stance::Attack => attack[seat].extend(tiles.iter().map(|&t| t as usize)),
                    Stance::Hold => tiles.iter().for_each(|&t| held[t as usize] = true),
                }
                Ok(OrderEffect::BorderSet { stance: *stance, tiles: tiles.len() as u32 })
            };
            results[seat][index] = Some(outcome);
        }
    }
    for tiles in &mut attack {
        tiles.sort_unstable();
        tiles.dedup();
    }
    (attack, held)
}

fn collect_income(state: &mut GameState, events: &mut Vec<Event>) {
    let snapshots = EconomySnapshot::collect(state);
    for (seat, snapshot) in snapshots.iter().enumerate() {
        if state.empires()[seat].eliminated {
            continue;
        }
        let rules = &state.settings().rules;
        let amount = rules::income(rules, snapshot);
        let army = rules::army_income(rules, snapshot);
        let cap = rules::army_cap(rules, snapshot);
        if amount > 0 || army > 0 {
            let empire = state.empire_mut(seat as Seat);
            empire.treasury = empire.treasury.saturating_add(amount);
            let raised = empire.army.saturating_add(army);
            empire.army = raised.min(cap);
            let army_lost = raised - empire.army;
            events.push(Event::Income { seat: seat as Seat, amount, army, army_lost });
        }
    }
}

fn build_cities(
    state: &mut GameState,
    by_seat: &[&[Order]],
    seats_by_initiative: &[Seat],
    results: &mut Results,
    events: &mut Vec<Event>,
) {
    for &seat in seats_by_initiative {
        for (index, order) in by_seat[seat as usize].iter().enumerate() {
            let Order::BuildCity { tile } = *order else { continue };
            if results[seat as usize][index].is_some() {
                continue;
            }
            let outcome = rules::city_build_cost(state, seat, tile as usize).and_then(|price| {
                let empire = state.empire_mut(seat);
                if price > empire.treasury {
                    return Err(Rejection::NotEnoughGold);
                }
                empire.treasury -= price;
                let city = state.add_city(tile, seat, 1);
                events.push(Event::CityBuilt { seat, tile, city });
                Ok(OrderEffect::CityBuilt { city, gold_spent: price })
            });
            results[seat as usize][index] = Some(outcome);
        }
    }
}

fn expand(
    state: &mut GameState,
    by_seat: &[&[Order]],
    starting_claims: Vec<Request>,
    attack_borders: Vec<Vec<usize>>,
    held: &[bool],
    rank: &[u32],
    results: &mut Results,
    events: &mut Vec<Event>,
) {
    let mut requests = starting_claims;
    let first_order = requests.len();
    // (seat, index) of the order behind each request after the starting claims.
    let mut origins = Vec::new();

    for (seat, list) in by_seat.iter().enumerate() {
        let available = state.empires()[seat].treasury;
        let army = state.empires()[seat].army;
        let mut expanded = false;
        for (index, order) in list.iter().enumerate() {
            let Order::Expand { budget } = *order else { continue };
            if results[seat][index].is_some() {
                continue;
            }
            let rejection = if expanded {
                Some(Rejection::DuplicateExpand)
            } else if attack_borders[seat].is_empty() {
                Some(Rejection::NoAttackBorder)
            } else if budget == 0 {
                Some(Rejection::ZeroBudget)
            } else if available == 0 {
                Some(Rejection::NotEnoughGold)
            } else if army == 0 {
                Some(Rejection::NoArmy)
            } else {
                None
            };
            if let Some(rejection) = rejection {
                results[seat][index] = Some(Err(rejection));
                continue;
            }
            expanded = true;
            requests.push(Request {
                seat: seat as Seat,
                from: attack_borders[seat].clone(),
                limit: Limit::Spend { gold: budget.min(available), army },
            });
            origins.push((seat, index));
        }
    }

    let outcomes = expansion::run(state, &requests, rank, held, events);

    for (k, &(seat, index)) in origins.iter().enumerate() {
        let Limit::Spend { gold: budget, .. } = requests[first_order + k].limit else {
            unreachable!()
        };
        let outcome = outcomes[first_order + k];
        let empire = state.empire_mut(seat as Seat);
        empire.treasury -= outcome.spent; // spent <= budget <= treasury reserved above
        empire.army -= outcome.army_spent; // army_spent <= army reserved above
        results[seat][index] = Some(Ok(OrderEffect::Expanded {
            budget,
            gold_spent: outcome.spent,
            army_spent: outcome.army_spent,
            tiles_claimed: outcome.claimed,
            tiles_captured: outcome.captured,
        }));
    }
}

/// After captures: empires that lost their capital move it to their biggest city (highest
/// level, then oldest); empires without any city are eliminated and their land turns neutral.
fn resolve_captures(state: &mut GameState, events: &mut Vec<Event>) {
    for seat in 0..state.player_count() as Seat {
        let empire = &state.empires()[seat as usize];
        let Some(capital) = empire.capital_city else { continue };
        if empire.eliminated || state.city(capital).is_some_and(|c| c.owner == seat) {
            continue;
        }
        let next = state
            .cities()
            .iter()
            .filter(|c| c.owner == seat)
            .max_by_key(|c| (c.level, std::cmp::Reverse(c.id)))
            .map(|c| c.id);
        match next {
            Some(city) => {
                state.empire_mut(seat).capital_city = Some(city);
                events.push(Event::CapitalMoved { seat, city });
            }
            None => {
                for tile in 0..state.map().len() {
                    if state.owner(tile) == Some(seat) {
                        state.set_owner(tile, None, 0);
                    }
                }
                let empire = state.empire_mut(seat);
                empire.capital_city = None;
                empire.eliminated = true;
                diplomacy::forget(state, seat);
                events.push(Event::Eliminated { seat });
            }
        }
    }
}

/// Land tiles on the map, and land tiles owned per seat.
fn land_counts(state: &GameState) -> (u64, Vec<u64>) {
    let mut owned = vec![0u64; state.player_count()];
    let mut total = 0u64;
    let map = state.map();
    for tile in 0..map.len() {
        if map.terrain(tile).is_liveable() {
            total += 1;
            if let Some(seat) = state.owner(tile) {
                owned[seat as usize] += 1;
            }
        }
    }
    (total, owned)
}

fn check_victory(state: &mut GameState, events: &mut Vec<Event>) {
    let (total, owned) = land_counts(state);
    if total == 0 {
        return;
    }
    // Group seats by alliance; an empire without one is a group of its own.
    let mut groups: BTreeMap<(bool, u8), (u64, Vec<Seat>)> = BTreeMap::new();
    for empire in state.empires().iter().filter(|e| !e.eliminated) {
        let key = match state.alliance(empire.seat) {
            Some(alliance) => (false, alliance),
            None => (true, empire.seat),
        };
        let group = groups.entry(key).or_default();
        group.0 += owned[empire.seat as usize];
        group.1.push(empire.seat);
    }

    // The last empire (or alliance) left standing wins, whatever its share.
    if groups.len() == 1 && state.empires().iter().any(|e| e.eliminated) {
        let mut winners = groups.into_values().next().map(|(_, seats)| seats).unwrap_or_default();
        winners.sort_unstable();
        events.push(Event::Victory { seats: winners.clone() });
        state.set_winners(winners);
        return;
    }
    let threshold = u64::from(state.settings().victory_percent);
    let qualifying: Vec<&(u64, Vec<Seat>)> =
        groups.values().filter(|(land, _)| land * 100 >= threshold * total).collect();
    let Some(best) = qualifying.iter().map(|(land, _)| *land).max() else {
        return;
    };
    // Groups tied for the highest share all win.
    let mut winners: Vec<Seat> = qualifying
        .iter()
        .filter(|(land, _)| *land == best)
        .flat_map(|(_, seats)| seats.iter().copied())
        .collect();
    winners.sort_unstable();
    events.push(Event::Victory { seats: winners.clone() });
    state.set_winners(winners);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        border::border_tiles,
        cost::CostTable,
        map::Map,
        rules::{EconomySnapshot, Rules},
        state::{GameSettings, PlayerSetup},
    };

    const COSTS: CostTable = CostTable::new([999, 25, 10, 15, 80, 60, 20, 100]);

    fn game(map: &str, players: usize, tweak: impl FnOnce(&mut GameSettings)) -> GameState {
        let mut settings = GameSettings::default_for(players);
        settings.victory_percent = 100; // tiny maps: don't end the game by accident
        tweak(&mut settings);
        let setups: Vec<PlayerSetup> = (0..players)
            .map(|i| PlayerSetup { color: i as u32, base_costs: COSTS, start_tiles: None })
            .collect();
        GameState::new(Map::parse(map, None).unwrap(), settings, &setups, 1).unwrap()
    }

    fn play(state: &GameState, orders: Vec<(Seat, Vec<Order>)>) -> TurnOutcome {
        apply_turn(state, &orders).unwrap()
    }

    fn owners(state: &GameState) -> Vec<Option<Seat>> {
        (0..state.map().len()).map(|t| state.owner(t)).collect()
    }

    fn result(outcome: &TurnOutcome, seat: Seat, index: u32) -> &Result<OrderEffect, Rejection> {
        &outcome.reports.iter().find(|r| r.seat == seat && r.index == index).unwrap().result
    }

    #[test]
    fn capital_claims_free_start_area_and_earns_income() {
        let state = game("PPPPPPP", 1, |s| s.rules.capital_claim_budget = 30);
        let out = play(&state, vec![(0, vec![Order::PlaceCapital { tile: 3 }])]);
        // 30 path cost = two plain steps each way.
        assert_eq!(owners(&out.state), vec![None, Some(0), Some(0), Some(0), Some(0), Some(0), None]);
        let empire = out.state.empire(0).unwrap();
        assert!(empire.capital_city.is_some());
        // Starting claim is free. Income was collected with only the capital owned:
        // 50 base + 1 tile + 25 for the capital city.
        assert_eq!(empire.treasury, 100 + 76);
        assert_eq!(out.state.turn(), 1);
        assert!(matches!(result(&out, 0, 0), Ok(OrderEffect::CapitalPlaced { .. })));
    }

    #[test]
    fn orders_before_a_capital_are_rejected() {
        let state = game("PPPP", 1, |_| {});
        let out = play(
            &state,
            vec![(0, vec![Order::BuildCity { tile: 0 }, Order::Expand { budget: 10 }])],
        );
        assert_eq!(result(&out, 0, 0), &Err(Rejection::NoCapital));
        assert_eq!(result(&out, 0, 1), &Err(Rejection::NoCapital));
        assert_eq!(out.state.empire(0).unwrap().treasury, 100); // no income without a capital
    }

    #[test]
    fn invalid_capitals_are_rejected() {
        let state = game("PWP", 2, |s| s.rules.capital_claim_budget = 0);
        let out = play(
            &state,
            vec![
                (0, vec![Order::PlaceCapital { tile: 0 }, Order::PlaceCapital { tile: 2 }]),
                (1, vec![Order::PlaceCapital { tile: 1 }, Order::PlaceCapital { tile: 9 }]),
            ],
        );
        assert!(result(&out, 0, 0).is_ok());
        assert_eq!(result(&out, 0, 1), &Err(Rejection::AlreadyHasCapital));
        assert_eq!(result(&out, 1, 0), &Err(Rejection::NotLiveable));
        assert_eq!(result(&out, 1, 1), &Err(Rejection::OutOfBounds));
    }

    #[test]
    fn same_capital_tile_goes_to_initiative() {
        let state = game("PPPPP", 2, |s| s.rules.capital_claim_budget = 0);
        let orders = vec![
            (0, vec![Order::PlaceCapital { tile: 2 }]),
            (1, vec![Order::PlaceCapital { tile: 2 }]),
        ];
        // Turn 0: seat 0 has rank 0.
        let out = play(&state, orders.clone());
        assert!(result(&out, 0, 0).is_ok());
        assert_eq!(result(&out, 1, 0), &Err(Rejection::TileOwned { owner: 0 }));
    }

    /// One seat with a capital at `tile` and no starting claim, after turn 0.
    fn started(map: &str, tile: u32, treasury: u32) -> GameState {
        let mut state = game(map, 1, |s| s.rules.capital_claim_budget = 0);
        state = play(&state, vec![(0, vec![Order::PlaceCapital { tile }])]).state;
        state.empire_mut(0).treasury = treasury;
        state
    }

    /// Orders that mark `tiles` as an Attack border part and expand from it with `budget`.
    fn attack(tiles: &[u32], budget: u32) -> Vec<Order> {
        vec![
            Order::SetBorder { tiles: tiles.to_vec(), stance: Stance::Attack },
            Order::Expand { budget },
        ]
    }

    #[test]
    fn expansion_grows_cheapest_first_and_spends_gold() {
        let state = started("PPPPPPPPP", 4, 0);
        // Turn 1 income: 50 base + 1 tile + 25 capital city = 76 gold.
        let out = play(&state, vec![(0, attack(&[4], 30))]);
        assert_eq!(result(&out, 0, 0), &Ok(OrderEffect::BorderSet { stance: Stance::Attack, tiles: 1 }));
        assert_eq!(
            result(&out, 0, 1),
            &Ok(OrderEffect::Expanded { budget: 30, gold_spent: 30, army_spent: 4, tiles_claimed: 2, tiles_captured: 0 })
        );
        // Both neighbours cost 15; ties go to the lower tile index.
        let expected: Vec<Option<Seat>> =
            [None, None, None, Some(0), Some(0), Some(0), None, None, None].to_vec();
        assert_eq!(owners(&out.state), expected);
        assert_eq!(out.state.empire(0).unwrap().treasury, 76 - 30);
        assert_eq!(claimed_tiles(&out), vec![3, 5]);
    }

    fn claimed_tiles(out: &TurnOutcome) -> Vec<u32> {
        out.events
            .iter()
            .filter_map(|e| match e {
                Event::TileClaimed { tile, .. } => Some(*tile),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn expansion_grows_only_from_attack_parts() {
        // Start area 3..=5; borders at 3 and 5. Attack only the right side.
        let mut state = game(&"P".repeat(9), 1, |s| s.rules.capital_claim_budget = 15);
        state = play(&state, vec![(0, vec![Order::PlaceCapital { tile: 4 }])]).state;
        state.empire_mut(0).treasury = 1000;
        let out = play(&state, vec![(0, attack(&[5], 30))]);
        assert_eq!(claimed_tiles(&out), vec![6, 7]);
    }

    #[test]
    fn expansion_stops_when_nothing_is_left_to_claim() {
        let state = started("WPPPW", 2, 1000);
        let out = play(&state, vec![(0, attack(&[2], 5000))]);
        // Two land tiles; water is crossed but leads nowhere.
        assert_eq!(result(&out, 0, 1), &Ok(OrderEffect::Expanded { budget: 1076, gold_spent: 30, army_spent: 4, tiles_claimed: 2, tiles_captured: 0 }));
    }

    #[test]
    fn expand_needs_an_attack_border() {
        let state = started("PPPPP", 2, 100);
        let out = play(&state, vec![(0, vec![Order::Expand { budget: 50 }])]);
        assert_eq!(result(&out, 0, 0), &Err(Rejection::NoAttackBorder));

        // Hold is accepted but doesn't enable Expand.
        let orders = vec![Order::SetBorder { tiles: vec![2], stance: Stance::Hold }, Order::Expand { budget: 50 }];
        let out = play(&state, vec![(0, orders)]);
        assert_eq!(result(&out, 0, 0), &Ok(OrderEffect::BorderSet { stance: Stance::Hold, tiles: 1 }));
        assert_eq!(result(&out, 0, 1), &Err(Rejection::NoAttackBorder));
        assert!(claimed_tiles(&out).is_empty());
    }

    #[test]
    fn border_parts_must_be_your_border() {
        let mut state = game(&"P".repeat(9), 1, |s| s.rules.capital_claim_budget = 15);
        state = play(&state, vec![(0, vec![Order::PlaceCapital { tile: 4 }])]).state;
        let set = |tiles: Vec<u32>| Order::SetBorder { tiles, stance: Stance::Attack };
        let out = play(&state, vec![(0, vec![
            set(vec![3, 4]),  // 4 is inside the territory
            set(vec![0]),     // neutral
            set(vec![]),
            set(vec![3; MAX_BORDER_PART_TILES + 1]),
            set(vec![3, 5]),
        ])]);
        assert_eq!(result(&out, 0, 0), &Err(Rejection::NotBorderTile { tile: 4 }));
        assert_eq!(result(&out, 0, 1), &Err(Rejection::NotBorderTile { tile: 0 }));
        assert_eq!(result(&out, 0, 2), &Err(Rejection::BadBorderSize));
        assert_eq!(result(&out, 0, 3), &Err(Rejection::BadBorderSize));
        assert!(result(&out, 0, 4).is_ok());
    }

    #[test]
    fn only_one_expand_per_turn() {
        let state = started("PPPPPPPPP", 4, 0);
        let mut orders = attack(&[4], 15);
        orders.push(Order::Expand { budget: 15 });
        let out = play(&state, vec![(0, orders)]);
        assert!(result(&out, 0, 1).is_ok());
        assert_eq!(result(&out, 0, 2), &Err(Rejection::DuplicateExpand));
        assert_eq!(claimed_tiles(&out).len(), 1);
    }

    #[test]
    fn expansion_shape_does_not_depend_on_cost_scale() {
        // Same relative costs, one empire's costs and budget ×3: identical claims in the same order.
        const MAP: &str = "\
PPPPPPPPPPPPPPP
PPPFFFPPPPMMPPP
PPPFFFPPPPMMPPP
PPPPPPPRRRRRRPP
PPDDDPPPPPPPPPP
PPDDDPPPPFFFPPP
PPPPPPPPPFFFPPP
PPPPPPPPPPPPPPP";
        let run = |factor: u32| {
            let base = CostTable::new(COSTS.as_array().map(|c| c * factor));
            let mut settings = GameSettings::default_for(1);
            settings.victory_percent = 100;
            settings.rules.capital_claim_budget = 0;
            let setups = [PlayerSetup { color: 0, base_costs: base, start_tiles: None }];
            let mut state = GameState::new(Map::parse(MAP, None).unwrap(), settings, &setups, 1).unwrap();
            state = play(&state, vec![(0, vec![Order::PlaceCapital { tile: 2 * 15 + 1 }])]).state;
            state.empire_mut(0).treasury = 400 * factor;
            state.empire_mut(0).army = 1_000_000; // gold is the limit here, not army
            let out = play(&state, vec![(0, attack(&[2 * 15 + 1], 400 * factor))]);
            claimed_tiles(&out)
        };
        let normal = run(1);
        assert!(normal.len() > 10, "expected a sizeable expansion, got {normal:?}");
        assert_eq!(run(3), normal);
    }

    #[test]
    fn expansion_budget_is_capped_by_the_treasury() {
        let state = started("PPPPPPPPP", 4, 0);
        let out = play(&state, vec![(0, attack(&[4], 1000))]);
        // 76 gold after income: five plain tiles (75).
        assert_eq!(
            result(&out, 0, 1),
            &Ok(OrderEffect::Expanded { budget: 76, gold_spent: 75, army_spent: 10, tiles_claimed: 5, tiles_captured: 0 })
        );
        assert_eq!(out.state.empire(0).unwrap().treasury, 1);
    }

    #[test]
    fn chosen_start_size_claims_that_many_tiles_cheapest_first() {
        // River (10) is cheaper than plain (15): the start area follows it.
        let mut settings = GameSettings::default_for(2);
        settings.victory_percent = 100;
        let setups = [
            PlayerSetup { color: 0, base_costs: COSTS, start_tiles: Some(4) },
            PlayerSetup { color: 1, base_costs: COSTS, start_tiles: Some(1) },
        ];
        let state = GameState::new(Map::parse("PPPPRRRRR\nPPPPPPPPP", None).unwrap(), settings, &setups, 1).unwrap();
        let out = play(&state, vec![
            (0, vec![Order::PlaceCapital { tile: 4 }]),
            (1, vec![Order::PlaceCapital { tile: 9 }]),
        ]);
        let owned = |seat: Seat| (0..18).filter(|&t| out.state.owner(t) == Some(seat)).collect::<Vec<_>>();
        assert_eq!(owned(0), vec![4, 5, 6, 7]); // capital + 3 river tiles
        assert_eq!(owned(1), vec![9]); // 1 = just the capital
    }

    #[test]
    fn army_is_raised_like_gold_and_capped_by_territory() {
        // One owned tile after the start claim at control 100.
        let state = started("PPPPP", 2, 0);
        let army = state.empire(0).unwrap().army;
        let out = play(&state, vec![]);
        // 10 base + 0 (1 tile × 0.5, rounded down) + 10 capital city = 20.
        let income = out.events.iter().find_map(|e| match e {
            Event::Income { seat: 0, army, army_lost, .. } => Some((*army, *army_lost)),
            _ => None,
        });
        assert_eq!(income, Some((20, 0)));
        assert_eq!(out.state.empire(0).unwrap().army, army + 20);

        // Cap: 100 base + 2 (1 tile) + 50 (one city level) = 152; the surplus is lost.
        let mut full = state.clone();
        full.empire_mut(0).army = 150;
        let out = play(&full, vec![]);
        assert_eq!(out.state.empire(0).unwrap().army, 152);
        assert!(out.events.contains(&Event::Income { seat: 0, amount: 76, army: 20, army_lost: 18 }));
    }

    #[test]
    fn army_income_is_scaled_by_control() {
        let rules = Rules::default();
        let full = EconomySnapshot { has_capital: true, land_tiles: 200, land_control: 200 * 100, ..Default::default() };
        let half = EconomySnapshot { land_control: 200 * 50, ..full.clone() };
        assert_eq!(rules::army_income(&rules, &full), 10 + 100);
        assert_eq!(rules::army_income(&rules, &half), 10 + 50);
        // The cap counts tiles, not control.
        assert_eq!(rules::army_cap(&rules, &full), rules::army_cap(&rules, &half));
    }

    /// Like `started`, with army rules changed and the army set to `army` after the capital.
    fn started_with_army(map: &str, tile: u32, treasury: u32, army: u32, tweak: impl FnOnce(&mut Rules)) -> GameState {
        let mut state = game(map, 1, |s| {
            s.rules.capital_claim_budget = 0;
            tweak(&mut s.rules);
        });
        state = play(&state, vec![(0, vec![Order::PlaceCapital { tile }])]).state;
        state.empire_mut(0).treasury = treasury;
        state.empire_mut(0).army = army;
        state
    }

    #[test]
    fn expansion_needs_army() {
        let state = started_with_army("PPPPPPPPP", 4, 1000, 0, |r| {
            r.army_base_income = 0;
            r.army_city_income = 0;
        });
        let out = play(&state, vec![(0, attack(&[4], 500))]);
        assert_eq!(result(&out, 0, 1), &Err(Rejection::NoArmy));
    }

    #[test]
    fn expansion_stops_when_the_army_runs_out() {
        // Only the capital city's 10 army this turn: five plain tiles at 2 army each, even though
        // there's gold for all eight.
        let state = started_with_army("PPPPPPPPP", 4, 1000, 0, |r| r.army_base_income = 0);
        let out = play(&state, vec![(0, attack(&[4], 500))]);
        assert_eq!(
            result(&out, 0, 1),
            &Ok(OrderEffect::Expanded { budget: 500, gold_spent: 75, army_spent: 10, tiles_claimed: 5, tiles_captured: 0 })
        );
        assert_eq!(out.state.empire(0).unwrap().army, 0);
        assert_eq!(out.state.empire(0).unwrap().treasury, 1076 - 75);
    }

    #[test]
    fn army_price_follows_the_path_cost() {
        let rules = Rules::default();
        assert_eq!(rules::expansion_army_price(&rules, 15), 2); // plain: 1.5 rounded up
        assert_eq!(rules::expansion_army_price(&rules, 100), 10); // mountain
        assert_eq!(rules::expansion_army_price(&rules, 0), 0);
    }

    #[test]
    fn expansion_rejects_a_zero_budget() {
        let state = started("PPP", 1, 0);
        let out = play(&state, vec![(0, attack(&[1], 0))]);
        assert_eq!(result(&out, 0, 1), &Err(Rejection::ZeroBudget));
    }

    #[test]
    fn expansion_crosses_water_without_claiming_it() {
        let state = started("PWWP", 0, 0);
        let out = play(&state, vec![(0, attack(&[0], 76))]);
        // Plain → water (25 + 75 penalty) → water (25) → plain (15 + 75 penalty) = 215 > 76.
        assert_eq!(owners(&out.state), vec![Some(0), None, None, None]);

        let mut rich = state.clone();
        rich.empire_mut(0).treasury = 1000;
        let out = play(&rich, vec![(0, attack(&[0], 1000))]);
        assert_eq!(owners(&out.state), vec![Some(0), None, None, Some(0)]);
        assert!(matches!(
            result(&out, 0, 1),
            Ok(OrderEffect::Expanded { gold_spent: 215, tiles_claimed: 1, .. })
        ));
    }

    #[test]
    fn contested_tile_goes_to_initiative_which_rotates() {
        // Capitals at 0 and 4, both reach tile 2 for 30 gold.
        let setup = |turn_offset: bool| {
            let mut state = game("PPPPP", 2, |s| s.rules.capital_claim_budget = 0);
            let capitals = vec![
                (0, vec![Order::PlaceCapital { tile: 0 }]),
                (1, vec![Order::PlaceCapital { tile: 4 }]),
            ];
            state = play(&state, capitals).state; // now turn 1
            if turn_offset {
                state = play(&state, vec![]).state; // turn 2
            }
            for seat in 0..2 {
                state.empire_mut(seat).treasury = 0;
            }
            state
        };
        let orders = vec![
            (0, attack(&[0], 30)),
            (1, attack(&[4], 30)),
        ];
        // Turn 1: seat 1 has rank 0, so it takes tile 2.
        let out = play(&setup(false), orders.clone());
        assert_eq!(owners(&out.state), vec![Some(0), Some(0), Some(1), Some(1), Some(1)]);
        // Turn 2: seat 0 has rank 0.
        let out = play(&setup(true), orders);
        assert_eq!(owners(&out.state), vec![Some(0), Some(0), Some(0), Some(1), Some(1)]);
    }

    #[test]
    fn cheaper_claims_happen_first_regardless_of_initiative() {
        // Seat 0 reaches tile 2 through forest (20 + 20); seat 1 through plain (15 + 15).
        let mut state = game("PFFPP", 2, |s| s.rules.capital_claim_budget = 0);
        state = play(
            &state,
            vec![(0, vec![Order::PlaceCapital { tile: 0 }]), (1, vec![Order::PlaceCapital { tile: 4 }])],
        )
        .state;
        state = play(&state, vec![]).state; // turn 2: seat 0 has initiative
        let out = play(
            &state,
            vec![
                (0, attack(&[0], 40)),
                (1, attack(&[4], 40)),
            ],
        );
        // Tile 2 is forest: seat 0 pays 20 + 20 = 40, seat 1 pays 15 + 20 = 35 → seat 1 first.
        assert_eq!(out.state.owner(2), Some(1));
    }

    #[test]
    fn building_cities() {
        let mut state = game("PPPPP", 1, |s| s.rules.capital_claim_budget = 15);
        state = play(&state, vec![(0, vec![Order::PlaceCapital { tile: 2 }])]).state;
        state.empire_mut(0).treasury = 225; // + 50 base + 4 (3 tiles) + 25 capital = 304
        let out = play(
            &state,
            vec![(0, vec![
                Order::BuildCity { tile: 0 },  // neutral
                Order::BuildCity { tile: 2 },  // the capital
                Order::BuildCity { tile: 1 },  // ok: 200
                Order::BuildCity { tile: 3 },  // 104 left: not enough
            ])],
        );
        assert_eq!(result(&out, 0, 0), &Err(Rejection::NotYourTile));
        assert_eq!(result(&out, 0, 1), &Err(Rejection::CityExists));
        assert!(matches!(result(&out, 0, 2), Ok(OrderEffect::CityBuilt { gold_spent: 200, .. })));
        assert_eq!(result(&out, 0, 3), &Err(Rejection::NotEnoughGold));
        assert_eq!(out.state.empire(0).unwrap().treasury, 104);
        assert_eq!(out.state.cities().len(), 2);
        // Next turn the new city adds income.
        let next = play(&out.state, vec![]);
        assert_eq!(next.state.empire(0).unwrap().treasury, 104 + 50 + 4 + 2 * 25);
        assert_eq!(out.state.city_at(1).map(|c| c.owner), Some(0));
    }

    #[test]
    fn victory_ends_the_game() {
        let state = game("PPPPWWWW\nPPPPWWWW", 1, |s| {
            s.victory_percent = 50;
            s.rules.capital_claim_budget = 15;
        });
        let out = play(&state, vec![(0, vec![Order::PlaceCapital { tile: 0 }])]);
        // 3 of 8 land tiles.
        assert!(!out.state.is_over());
        assert_eq!(land_share(&out.state, &[0]), 37);
        // Borders: 1 (next to 2) and 8 (next to 9). Attack from 1 claims 2.
        let out = play(&out.state, vec![(0, attack(&[1], 15))]);
        assert!(out.state.is_over());
        assert_eq!(out.state.winners(), &[0]);
        assert_eq!(out.events.last(), Some(&Event::Victory { seats: vec![0] }));
        assert!(matches!(apply_turn(&out.state, &[]), Err(EngineError::InvalidTurn(_))));
    }

    #[test]
    fn allies_win_on_their_combined_share() {
        let mut state = game("PPPPPPPPPP", 3, |s| {
            s.victory_percent = 50;
            s.rules.capital_claim_budget = 15;
        });
        state.set_alliance(0, Some(0));
        state.set_alliance(2, Some(0));
        let out = play(
            &state,
            vec![
                (0, vec![Order::PlaceCapital { tile: 1 }]),
                (1, vec![Order::PlaceCapital { tile: 5 }]),
                (2, vec![Order::PlaceCapital { tile: 8 }]),
            ],
        );
        // Each owns 3 tiles: alone 30%, the alliance 60%.
        assert_eq!(out.state.winners(), &[0, 2]);
    }

    #[test]
    fn bad_turn_input_is_an_error() {
        let state = game("PP", 2, |_| {});
        assert!(matches!(apply_turn(&state, &[(2, vec![])]), Err(EngineError::InvalidTurn(_))));
        assert!(matches!(
            apply_turn(&state, &[(0, vec![]), (0, vec![])]),
            Err(EngineError::InvalidTurn(_))
        ));
    }

    #[test]
    fn too_many_orders_are_rejected() {
        let state = started("PPP", 1, 0);
        let orders = vec![Order::BuildCity { tile: 9 }; MAX_ORDERS_PER_TURN + 2];
        let out = play(&state, vec![(0, orders)]);
        assert_eq!(out.reports.len(), MAX_ORDERS_PER_TURN + 2);
        assert_eq!(result(&out, 0, MAX_ORDERS_PER_TURN as u32), &Err(Rejection::TooManyOrders));
        assert_eq!(result(&out, 0, 0), &Err(Rejection::OutOfBounds));
    }

    // ------------------------------------------------------------- zone of control

    /// A row of 101 plain tiles, all owned by seat 0, capital at tile 0.
    fn long_empire(tweak: impl FnOnce(&mut GameSettings)) -> GameState {
        let mut state = game(&"P".repeat(101), 2, tweak);
        for tile in 0..101 {
            state.set_owner(tile, Some(0), 0);
        }
        let capital = state.add_city(0, 0, 1);
        state.empire_mut(0).capital_city = Some(capital);
        state.recompute_control();
        state
    }

    #[test]
    fn control_falls_off_from_the_capital() {
        let state = long_empire(|_| {});
        // Defaults: 100 at the capital, 0 at 60 tiles, minimum 10.
        assert_eq!(state.control(0), 100);
        assert_eq!(state.control(30), 50);
        assert_eq!(state.control(54), 10);
        assert_eq!(state.control(100), 10);
        assert!((1..60).all(|t| state.control(t) <= state.control(t - 1)));
    }

    #[test]
    fn cities_add_control_on_their_own_tiles_only() {
        let mut state = long_empire(|_| {});
        // Seat 1 owns tiles 95..=100 with a city at 98 but no capital.
        for tile in 95..=100 {
            state.set_owner(tile, Some(1), 0);
        }
        state.add_city(98, 1, 1);
        // Seat 0 city at 80: +50 at 80, +25 at 70/90, nothing at 100+.
        state.add_city(80, 0, 1);
        state.recompute_control();

        assert_eq!(state.control(80), 50);
        assert_eq!(state.control(70), 25);
        assert_eq!(state.control(94), 15); // 50 × 6/20
        // Seat 1's city works for seat 1 even without a capital; seat 0's city doesn't reach it.
        assert_eq!(state.control(98), 50);
        assert_eq!(state.control(100), 45);
        // Capped at 100 near the capital.
        state.add_city(2, 0, 1);
        state.recompute_control();
        assert_eq!(state.control(2), 100);
    }

    #[test]
    fn neutral_tiles_have_no_control() {
        let state = started("PPPP", 0, 0);
        assert_eq!(state.control(0), 100);
        assert_eq!(state.control(3), 0);
    }

    #[test]
    fn low_control_land_pays_less() {
        // Two 20-tile empires on the same row: one hugging the capital, one 80 tiles away.
        let full = long_empire(|_| {});
        let mut close = full.clone();
        let mut far = full.clone();
        for tile in 21..101 {
            close.set_owner(tile, None, 0);
        }
        for tile in 1..81 {
            far.set_owner(tile, None, 0);
        }
        close.recompute_control();
        far.recompute_control();

        let snap = |s: &GameState| EconomySnapshot::collect(s)[0].clone();
        let (close_snap, far_snap) = (snap(&close), snap(&far));
        assert_eq!(close_snap.land_tiles, far_snap.land_tiles);
        assert!(close_snap.land_control > far_snap.land_control);
        let rules = &full.settings().rules;
        assert!(rules::income(rules, &close_snap) > rules::income(rules, &far_snap));
    }

    #[test]
    fn control_grid_takes_the_median_of_owned_tiles() {
        use crate::control::{EMPTY_CELL, control_grid};
        // Row of 101 tiles, capital at 0. Cells of 10 tiles: 11 columns, 1 row.
        let mut state = long_empire(|_| {});
        for tile in 95..101 {
            state.set_owner(tile, None, 0);
        }
        state.recompute_control();
        let grid = control_grid(&state, 10);
        assert_eq!(grid.len(), 11);
        // Cell 0 = tiles 0..10: controls 100, 98, 96, 95, 93, 91, 90, 88, 86, 85 → lower median 93.
        let mut cell0: Vec<u8> = (0..10).map(|t| state.control(t)).collect();
        cell0.sort_unstable();
        assert_eq!(grid[0], cell0[4]);
        // Cell 9 = tiles 90..100, only 90..95 owned (all at the minimum 10).
        assert_eq!(grid[9], 10);
        // Cell 10 = tile 100 only, which is neutral.
        assert_eq!(grid[10], EMPTY_CELL);
        // Cell size larger than the map: one cell.
        assert_eq!(control_grid(&state, 500).len(), 1);
    }

    #[test]
    fn control_is_rebuilt_after_load_and_each_turn() {
        let mut state = long_empire(|_| {});
        let loaded = GameState::from_bytes(&state.to_bytes()).unwrap();
        assert_eq!(loaded.control_map(), state.control_map());

        // A city built this turn raises control around it by the end of the turn.
        assert_eq!(state.control(90), 10); // beyond the capital's range: the minimum
        state.empire_mut(0).treasury = 1000;
        let out = play(&state, vec![(0, vec![Order::BuildCity { tile: 90 }])]);
        assert!(result(&out, 0, 0).is_ok());
        // The capital adds nothing this far out; the minimum is a floor, not a bonus.
        assert_eq!(out.state.control(90), 50);
    }

    // ------------------------------------------------------------- scripted game (golden)

    const GOLDEN_MAP: &str = "\
PPPPFFFMMMPPPPPP
PPRRRFFMMDDDPPPP
PPPPRFFFMDDDPPII
WWWPRRPPPPPPPPII
WWWWPRRPPFFFPPPP
WWWPPPRRPPFFPMMM
PPPPPPPRPPPPPMMM
PPPPDDDRRRPPPPPP";

    /// Attack from the whole border of `seat` with `budget`.
    fn attack_all(state: &GameState, seat: Seat, budget: u32) -> (Seat, Vec<Order>) {
        (seat, attack(&border_tiles(state, seat), budget))
    }

    /// The orders of scripted turn `k` (border parts depend on the state, so they're built from it).
    fn scripted_turn(state: &GameState, k: usize) -> Vec<(Seat, Vec<Order>)> {
        match k {
            0 => vec![
                (0, vec![Order::PlaceCapital { tile: 17 }]),
                (1, vec![Order::PlaceCapital { tile: 30 }]),
                (2, vec![Order::PlaceCapital { tile: 120 }]),
            ],
            1 => (0..3).map(|seat| attack_all(state, seat, 120)).collect(),
            2 => vec![
                {
                    let (seat, mut orders) = attack_all(state, 0, 500);
                    orders.insert(0, Order::BuildCity { tile: 18 });
                    (seat, orders)
                },
                attack_all(state, 1, 500),
                // Seat 2: only the first border tile attacks, the rest holds.
                {
                    let border = border_tiles(state, 2);
                    let mut orders = attack(&border[..1], 160);
                    orders.push(Order::SetBorder { tiles: border[1..].to_vec(), stance: Stance::Hold });
                    (2, orders)
                },
            ],
            3 => vec![],
            _ => (0..3).map(|seat| attack_all(state, seat, 1000)).collect(),
        }
    }

    const SCRIPTED_TURNS: usize = 5;

    fn golden_game() -> (GameState, Vec<Event>) {
        let mut state = game(GOLDEN_MAP, 3, |s| s.victory_percent = 90);
        let mut all_events = Vec::new();
        for k in 0..SCRIPTED_TURNS {
            let out = play(&state, scripted_turn(&state, k));
            all_events.extend(out.events);
            state = out.state;
        }
        (state, all_events)
    }

    #[test]
    fn scripted_game_is_deterministic() {
        let (a, events_a) = golden_game();
        let (b, events_b) = golden_game();
        assert_eq!(a, b);
        assert_eq!(events_a, events_b);
        // Round-trips through the saved format mid-game too.
        assert_eq!(GameState::from_bytes(&a.to_bytes()).unwrap(), a);
    }

    #[test]
    fn scripted_game_matches_golden_hash() {
        // If this fails, the rules changed. Update the value only when the change is intended.
        assert_eq!(golden_game().0.state_hash(), GOLDEN_GAME_HASH);
    }

    const GOLDEN_GAME_HASH: u64 = 8785572284591574845;


    #[test]
    fn seat_order_of_submission_does_not_matter() {
        let mut state = game(GOLDEN_MAP, 3, |s| s.victory_percent = 90);
        for k in 0..SCRIPTED_TURNS {
            let turn = scripted_turn(&state, k);
            let forward = play(&state, turn.clone());
            let mut reversed_turn = turn.clone();
            reversed_turn.reverse();
            let reversed = play(&state, reversed_turn);
            let mut rotated_turn = turn.clone();
            if !rotated_turn.is_empty() {
                rotated_turn.rotate_left(1);
            }
            let rotated = play(&state, rotated_turn);
            assert_eq!(forward, reversed);
            assert_eq!(forward, rotated);
            state = forward.state;
        }
    }
}

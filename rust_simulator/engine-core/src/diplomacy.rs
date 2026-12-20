//! The diplomacy phase of a turn (MULTYPLAYER.md §4.2).
//!
//! 1. **Pending changes from last turn take effect**: declared wars start, accepted peace ends a
//!    war (and starts a truce), accepted alliances form. Every change waits one turn so nobody is
//!    attacked in the turn war is declared, and the target can set Hold borders first.
//! 2. **This turn's orders**, in initiative order: `DeclareWar`, `ProposeAlliance`,
//!    `ProposePeace`, `RespondProposal`. Declarations and accepted proposals become pending
//!    changes for next turn.
//! 3. **Old proposals expire** after `proposal_expiry_turns`.
//!
//! Alliances are groups: accepting an alliance puts both empires in the same group (joining the
//! one that exists), never more than `max_alliance_size` members.

use crate::{
    order::{Event, Order, OrderEffect, Rejection},
    state::{GameState, PairState, PendingChange, ProposalKind, Relation, Seat},
};

type Results = Vec<Vec<Option<Result<OrderEffect, Rejection>>>>;

pub(crate) fn resolve(
    state: &mut GameState,
    by_seat: &[&[Order]],
    seats_by_initiative: &[Seat],
    results: &mut Results,
    events: &mut Vec<Event>,
) {
    apply_pending(state, events);
    for &seat in seats_by_initiative {
        for (index, order) in by_seat[seat as usize].iter().enumerate() {
            if results[seat as usize][index].is_some() {
                continue;
            }
            let outcome = match *order {
                Order::DeclareWar { target } => declare_war(state, seat, target, events),
                Order::ProposeAlliance { target } => propose(state, seat, target, ProposalKind::Alliance, events),
                Order::ProposePeace { target } => propose(state, seat, target, ProposalKind::Peace, events),
                Order::RespondProposal { proposal, accept } => respond(state, seat, proposal, accept, events),
                _ => continue,
            };
            results[seat as usize][index] = Some(outcome);
        }
    }
    expire_proposals(state, events);
}

fn alive(state: &GameState, seat: Seat) -> bool {
    state.empire(seat).is_some_and(|e| !e.eliminated)
}

fn check_target(state: &GameState, seat: Seat, target: Seat) -> Result<(), Rejection> {
    if target == seat || !alive(state, target) {
        return Err(Rejection::InvalidTarget);
    }
    Ok(())
}

fn war_pending(state: &GameState, a: Seat, b: Seat) -> bool {
    state.pending_changes().iter().any(|c| {
        matches!(*c, PendingChange::War { by, target } if (by == a && target == b) || (by == b && target == a))
    })
}

fn declare_war(state: &mut GameState, seat: Seat, target: Seat, events: &mut Vec<Event>) -> Result<OrderEffect, Rejection> {
    check_target(state, seat, target)?;
    match state.relation(seat, target) {
        Relation::Alliance => return Err(Rejection::Allied),
        Relation::War => return Err(Rejection::AlreadyAtWar),
        Relation::Peace => {}
    }
    let truce = state.pair(seat, target).truce_until;
    if state.turn() < truce {
        return Err(Rejection::InTruce { until: truce });
    }
    if war_pending(state, seat, target) {
        return Err(Rejection::AlreadyProposed);
    }
    state.pending_mut().push(PendingChange::War { by: seat, target });
    // Open offers between them are void.
    state.proposals_mut().retain(|p| !((p.from == seat && p.to == target) || (p.from == target && p.to == seat)));
    events.push(Event::WarDeclared { by: seat, target });
    Ok(OrderEffect::WarDeclared { target })
}

fn alliance_fits(state: &GameState, a: Seat, b: Seat) -> bool {
    match (state.alliance(a), state.alliance(b)) {
        (Some(x), Some(y)) if x != y => false,
        _ => {
            let mut members = state.alliance_members(a);
            for m in state.alliance_members(b) {
                if !members.contains(&m) {
                    members.push(m);
                }
            }
            members.len() <= usize::from(state.settings().max_alliance_size)
        }
    }
}

fn propose(
    state: &mut GameState,
    seat: Seat,
    target: Seat,
    kind: ProposalKind,
    events: &mut Vec<Event>,
) -> Result<OrderEffect, Rejection> {
    check_target(state, seat, target)?;
    let relation = state.relation(seat, target);
    match kind {
        ProposalKind::Alliance => {
            if relation == Relation::Alliance {
                return Err(Rejection::Allied);
            }
            if relation == Relation::War || war_pending(state, seat, target) {
                return Err(Rejection::AlreadyAtWar);
            }
            if !alliance_fits(state, seat, target) {
                return Err(Rejection::AllianceFull);
            }
        }
        ProposalKind::Peace => {
            if relation != Relation::War {
                return Err(Rejection::NotAtWar);
            }
        }
    }
    let open = state.proposals().iter().any(|p| {
        p.kind == kind && ((p.from == seat && p.to == target) || (p.from == target && p.to == seat))
    });
    if open {
        return Err(Rejection::AlreadyProposed);
    }
    let proposal = state.add_proposal(seat, target, kind);
    events.push(Event::ProposalMade { proposal, from: seat, to: target, kind });
    Ok(OrderEffect::ProposalSent { proposal })
}

fn respond(
    state: &mut GameState,
    seat: Seat,
    id: u32,
    accept: bool,
    events: &mut Vec<Event>,
) -> Result<OrderEffect, Rejection> {
    let turn = state.turn();
    let Some(pos) = state.proposals().iter().position(|p| p.id == id && p.to == seat && p.turn < turn) else {
        return Err(Rejection::ProposalNotFound);
    };
    let p = state.proposals_mut().remove(pos);
    if accept {
        let change = match p.kind {
            ProposalKind::Alliance => PendingChange::Alliance { a: p.from, b: p.to },
            ProposalKind::Peace => PendingChange::Peace { a: p.from, b: p.to },
        };
        state.pending_mut().push(change);
    }
    events.push(Event::ProposalAnswered { proposal: p.id, from: p.from, to: p.to, kind: p.kind, accepted: accept });
    Ok(OrderEffect::ProposalAnswered { accepted: accept })
}

/// Applies last turn's decisions, skipping any that no longer make sense (an empire was
/// eliminated, or the alliance became full).
fn apply_pending(state: &mut GameState, events: &mut Vec<Event>) {
    let turn = state.turn();
    let changes = std::mem::take(state.pending_mut());
    for change in changes {
        match change {
            PendingChange::War { by, target } => {
                if alive(state, by) && alive(state, target) && state.relation(by, target) == Relation::Peace {
                    state.set_pair(by, target, PairState { at_war: true, war_since: turn, truce_until: 0 });
                    events.push(Event::WarStarted { a: by, b: target });
                }
            }
            PendingChange::Peace { a, b } => {
                if state.relation(a, b) == Relation::War {
                    let until = turn.saturating_add(state.settings().truce_turns);
                    state.set_pair(a, b, PairState { at_war: false, war_since: 0, truce_until: until });
                    events.push(Event::PeaceMade { a, b });
                }
            }
            PendingChange::Alliance { a, b } => {
                if alive(state, a)
                    && alive(state, b)
                    && state.relation(a, b) == Relation::Peace
                    && alliance_fits(state, a, b)
                {
                    let id = state.alliance(a).or(state.alliance(b)).unwrap_or_else(|| state.free_alliance_id());
                    state.set_alliance(a, Some(id));
                    state.set_alliance(b, Some(id));
                    events.push(Event::AllianceFormed { a, b });
                }
            }
        }
    }
}

fn expire_proposals(state: &mut GameState, events: &mut Vec<Event>) {
    let turn = state.turn();
    let expiry = state.settings().proposal_expiry_turns.max(1);
    let (keep, expired): (Vec<_>, Vec<_>) =
        std::mem::take(state.proposals_mut()).into_iter().partition(|p| turn.saturating_sub(p.turn) < expiry);
    *state.proposals_mut() = keep;
    for p in expired {
        events.push(Event::ProposalExpired { proposal: p.id, from: p.from, to: p.to, kind: p.kind });
    }
}

/// Removes an eliminated empire from diplomacy: wars end, alliance left, offers void.
pub(crate) fn forget(state: &mut GameState, seat: Seat) {
    for other in 0..state.player_count() as Seat {
        if other != seat {
            state.set_pair(seat, other, PairState::default());
        }
    }
    state.set_alliance(seat, None);
    state.proposals_mut().retain(|p| p.from != seat && p.to != seat);
    state.pending_mut().retain(|c| match *c {
        PendingChange::War { by, target } => by != seat && target != seat,
        PendingChange::Peace { a, b } | PendingChange::Alliance { a, b } => a != seat && b != seat,
    });
}

#[cfg(test)]
mod tests {
    use crate::{
        cost::CostTable,
        map::Map,
        order::{Event, Order, OrderEffect, Rejection, Stance},
        rules::{self, Rules},
        state::{GameSettings, GameState, PlayerSetup, Relation, Seat},
        turn::{TurnOutcome, apply_turn},
    };

    const COSTS: CostTable = CostTable::new([999, 25, 10, 15, 80, 60, 20, 100]);

    /// A 1×`len` plain strip split between seats by `owners` (one char per tile: '0', '1', '2' or
    /// '.'), with capitals at `capitals[seat]` and extra cities at `cities`.
    fn strip(owners: &str, capitals: &[u32], cities: &[(u32, Seat)]) -> GameState {
        let players = capitals.len();
        let mut settings = GameSettings::default_for(players);
        settings.victory_percent = 100;
        let setups: Vec<PlayerSetup> =
            (0..players).map(|i| PlayerSetup { color: i as u32, base_costs: COSTS, start_tiles: None }).collect();
        let map = Map::parse(&"P".repeat(owners.len()), None).unwrap();
        let mut state = GameState::new(map, settings, &setups, 1).unwrap();
        for (t, c) in owners.chars().enumerate() {
            if let Some(d) = c.to_digit(10) {
                state.set_owner(t, Some(d as Seat), 0);
            }
        }
        for (seat, &tile) in capitals.iter().enumerate() {
            let city = state.add_city(tile, seat as Seat, 1);
            state.empire_mut(seat as Seat).capital_city = Some(city);
        }
        for &(tile, seat) in cities {
            state.add_city(tile, seat, 1);
        }
        for seat in 0..players as Seat {
            state.empire_mut(seat).treasury = 100_000;
            state.empire_mut(seat).army = 100_000;
        }
        state
    }

    fn play(state: &GameState, orders: Vec<(Seat, Vec<Order>)>) -> TurnOutcome {
        apply_turn(state, &orders).unwrap()
    }

    fn result(out: &TurnOutcome, seat: Seat, index: u32) -> &Result<OrderEffect, Rejection> {
        &out.reports.iter().find(|r| r.seat == seat && r.index == index).unwrap().result
    }

    fn attack(tiles: &[u32], budget: u32) -> Vec<Order> {
        vec![Order::SetBorder { tiles: tiles.to_vec(), stance: Stance::Attack }, Order::Expand { budget }]
    }

    fn owners(state: &GameState) -> String {
        (0..state.map().len()).map(|t| state.owner(t).map_or('.', |s| char::from(b'0' + s))).collect()
    }

    /// Declares war (seat 0 on seat 1) and plays the turn it takes effect in.
    fn at_war(state: GameState) -> GameState {
        let out = play(&state, vec![(0, vec![Order::DeclareWar { target: 1 }])]);
        assert_eq!(result(&out, 0, 0), &Ok(OrderEffect::WarDeclared { target: 1 }));
        assert_eq!(out.state.relation(0, 1), Relation::Peace, "war starts next turn");
        let out = play(&out.state, vec![]);
        assert!(out.events.contains(&Event::WarStarted { a: 0, b: 1 }));
        assert_eq!(out.state.relation(0, 1), Relation::War);
        out.state
    }

    #[test]
    fn attack_borders_capture_enemy_tiles_only_at_war() {
        let state = strip("00000111111", &[0, 10], &[]);
        // At peace, expansion can't enter seat 1's land.
        let out = play(&state, vec![(0, attack(&[4], 1000))]);
        assert_eq!(owners(&out.state), "00000111111");

        let state = at_war(state);
        let out = play(&state, vec![(0, attack(&[4], 1000))]);
        assert!(matches!(result(&out, 0, 1), Ok(OrderEffect::Expanded { tiles_captured, .. }) if *tiles_captured > 0));
        assert!(out.events.iter().any(|e| matches!(e, Event::TileCaptured { seat: 0, from: 1, tile: 5 })));
        assert!(owners(&out.state).starts_with("000000"));
    }

    #[test]
    fn capture_price_grows_with_control_and_hold() {
        let rules = Rules::default();
        assert_eq!(rules::capture_multiplier_pct(&rules, 0, false), 150);
        assert_eq!(rules::capture_multiplier_pct(&rules, 100, false), 300);
        assert_eq!(rules::capture_multiplier_pct(&rules, 100, true), 600);
        assert_eq!(rules::capture_price(&rules, 15, 100, true), (90, 12));

        // In a game: the same budget takes fewer tiles when the defender holds its border.
        let state = at_war(strip("00000111111", &[0, 10], &[]));
        let free = play(&state, vec![(0, attack(&[4], 300))]);
        let hold = vec![Order::SetBorder { tiles: vec![5], stance: Stance::Hold }];
        let held = play(&state, vec![(0, attack(&[4], 300)), (1, hold)]);
        let captured = |out: &TurnOutcome| match result(out, 0, 1) {
            Ok(OrderEffect::Expanded { tiles_captured, .. }) => *tiles_captured,
            other => panic!("{other:?}"),
        };
        assert!(captured(&held) < captured(&free), "{} vs {}", captured(&held), captured(&free));
    }

    #[test]
    fn losing_the_capital_moves_it_then_losing_every_city_eliminates() {
        // Seat 1: capital next to the front (5), a second city far away (10).
        let state = at_war(strip("00000111111", &[0, 5], &[(10, 1)]));
        let out = play(&state, vec![(0, attack(&[4], 60))]);
        assert!(out.events.iter().any(|e| matches!(e, Event::CityCaptured { seat: 0, from: 1, .. })));
        let moved_to = out.state.city_at(10).unwrap().id;
        assert!(out.events.contains(&Event::CapitalMoved { seat: 1, city: moved_to }));
        assert_eq!(out.state.empire(1).unwrap().capital_city, Some(moved_to));

        // Taking the last city eliminates seat 1; its land turns neutral and seat 0 wins.
        let out = play(&out.state, vec![(0, attack(&[5], 100_000))]);
        assert!(out.events.contains(&Event::Eliminated { seat: 1 }));
        assert!(out.state.empire(1).unwrap().eliminated);
        assert_eq!(out.state.winners(), &[0]);
    }

    #[test]
    fn peace_is_proposed_answered_next_turn_and_starts_a_truce() {
        let state = at_war(strip("0011", &[0, 3], &[]));
        let out = play(&state, vec![(0, vec![Order::ProposePeace { target: 1 }])]);
        let Ok(OrderEffect::ProposalSent { proposal }) = *result(&out, 0, 0) else { panic!() };
        // It can't be answered in the turn it was made…
        let early = play(&state, vec![(0, vec![Order::ProposePeace { target: 1 }]), (1, vec![Order::RespondProposal { proposal, accept: true }])]);
        assert_eq!(result(&early, 1, 0), &Err(Rejection::ProposalNotFound));
        // …but next turn it can; peace takes effect the turn after.
        let out = play(&out.state, vec![(1, vec![Order::RespondProposal { proposal, accept: true }])]);
        assert_eq!(out.state.relation(0, 1), Relation::War);
        let out = play(&out.state, vec![]);
        assert!(out.events.contains(&Event::PeaceMade { a: 0, b: 1 }));
        assert_eq!(out.state.relation(0, 1), Relation::Peace);
        let out = play(&out.state, vec![(0, vec![Order::DeclareWar { target: 1 }])]);
        assert!(matches!(result(&out, 0, 0), Err(Rejection::InTruce { .. })));
    }

    #[test]
    fn alliances_form_as_groups_up_to_the_size_cap() {
        // Three empires; default max alliance size for 3 players is 2.
        let state = strip("001122", &[0, 2, 4], &[]);
        let out = play(&state, vec![(0, vec![Order::ProposeAlliance { target: 1 }])]);
        let Ok(OrderEffect::ProposalSent { proposal }) = *result(&out, 0, 0) else { panic!() };
        let out = play(&out.state, vec![(1, vec![Order::RespondProposal { proposal, accept: true }])]);
        let out = play(&out.state, vec![]);
        assert_eq!(out.state.relation(0, 1), Relation::Alliance);
        // Allies can't declare war on each other; the alliance is full.
        let out = play(&out.state, vec![
            (0, vec![Order::DeclareWar { target: 1 }]),
            (2, vec![Order::ProposeAlliance { target: 0 }]),
        ]);
        assert_eq!(result(&out, 0, 0), &Err(Rejection::Allied));
        assert_eq!(result(&out, 2, 0), &Err(Rejection::AllianceFull));
    }

    #[test]
    fn unanswered_proposals_expire() {
        let state = strip("0011", &[0, 3], &[]);
        let mut out = play(&state, vec![(0, vec![Order::ProposeAlliance { target: 1 }])]);
        for _ in 0..state.settings().proposal_expiry_turns {
            out = play(&out.state, vec![]);
        }
        assert!(out.state.proposals().is_empty());
        assert!(out.events.iter().any(|e| matches!(e, Event::ProposalExpired { from: 0, to: 1, .. })));
    }

    #[test]
    fn bots_reject_alliances_and_fight_wars_with_valid_orders() {
        use crate::bot::plan_orders;
        let state = strip("0000011111", &[0, 9], &[]);
        let out = play(&state, vec![(0, vec![Order::ProposeAlliance { target: 1 }])]);
        let orders = plan_orders(&out.state, 1);
        assert!(orders.iter().any(|o| matches!(o, Order::RespondProposal { accept: false, .. })));

        // At war, bots attack each other; every order stays valid.
        let mut state = at_war(state);
        for _ in 0..10 {
            let orders: Vec<_> = (0..2).map(|s| (s, plan_orders(&state, s))).collect();
            let out = play(&state, orders);
            let rejected: Vec<_> = out.reports.iter().filter(|r| r.result.is_err()).collect();
            assert!(rejected.is_empty(), "{rejected:?}");
            state = out.state;
            if state.is_over() {
                break;
            }
        }
    }
}

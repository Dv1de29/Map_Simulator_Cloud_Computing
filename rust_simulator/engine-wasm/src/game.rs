//! The JS-facing turn-based game: a thin wrapper around `engine_core::GameState` and `apply_turn`.
//!
//! Single-player runs entirely in the browser through this class. Structured data crosses the
//! boundary as JSON (orders in, reports/HUD data out); per-tile data crosses as typed arrays
//! (claimed tiles) or as pixel buffers read straight from WASM memory.

use engine_core::{
    CostTable, EconomySnapshot, Event, GameSettings, GameState, MISSING_COST, Map, Order,
    OrderReport, PendingChange, PlayerSetup, Proposal, Relation, Rules, Seat, apply_turn, land_share,
    rules,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use crate::colors::terrain_color;

/// `Game.new` setup, as JSON. Missing fields use the engine defaults.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetupJson {
    players: Vec<PlayerJson>,
    victory_percent: Option<u8>,
    starting_treasury: Option<u32>,
    starting_army: Option<u32>,
    rules: Option<Rules>,
    seed: Option<u64>,
}

#[derive(Deserialize)]
struct PlayerJson {
    /// 0xAABBGGRR, as used by the pixel buffers.
    color: u32,
    /// Movement cost per terrain, in `Terrain` order (8 values).
    costs: Vec<u32>,
    /// Starting area size in tiles (capital included); missing: the default radius.
    #[serde(rename = "startTiles")]
    start_tiles: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TurnJson<'a> {
    /// The turn number after resolving.
    turn: u32,
    reports: &'a [OrderReport],
    /// Every event except `TileClaimed` (those come from `claims()`).
    events: Vec<&'a Event>,
    tiles_claimed: usize,
    winners: &'a [Seat],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EmpireJson {
    seat: Seat,
    color: u32,
    treasury: u32,
    /// Gold this empire would earn if a turn were resolved now.
    income: u32,
    army: u32,
    /// Army this empire would raise if a turn were resolved now (before the cap).
    army_income: u32,
    /// Most army it can hold with its current territory.
    army_cap: u32,
    land_tiles: u64,
    land_share: u32,
    /// Average control (0–100) over owned land tiles.
    avg_control: u32,
    capital_tile: Option<u32>,
    cities: u64,
    eliminated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CityJson {
    id: u32,
    tile: u32,
    owner: Seat,
    level: u8,
    is_capital: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RelationJson {
    seat: Seat,
    relation: &'static str,
    war_since: Option<u32>,
    truce_until: Option<u32>,
    eliminated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiplomacyJson<'a> {
    turn: u32,
    alliance: Vec<Seat>,
    max_alliance_size: u8,
    relations: Vec<RelationJson>,
    proposals: Vec<&'a Proposal>,
    pending: Vec<&'a PendingChange>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TileJson {
    terrain: char,
    resource: char,
    resource_value: u32,
    owner: Option<Seat>,
    city: Option<u32>,
    control: u8,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewJson {
    reports: Vec<OrderReport>,
    tiles_claimed: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RulesJson<'a> {
    victory_percent: u8,
    rules: &'a Rules,
}

#[wasm_bindgen]
pub struct Game {
    state: GameState,
    terrain_buffer: Vec<u32>,
    ownership_buffer: Vec<u32>,
    control_buffer: Vec<u32>,
    diplomacy_buffer: Vec<u32>,
    /// Tiles claimed in the last `play_turn`, flattened `[seat, tile, seat, tile, ...]` in claim order.
    last_claims: Vec<u32>,
    /// Tiles the last `preview` would claim for the previewed seat.
    preview_claims: Vec<u32>,
}

fn js<E: std::fmt::Display>(e: E) -> JsError {
    JsError::new(&e.to_string())
}

fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("game data is always serializable")
}

#[wasm_bindgen]
impl Game {
    /// Starts a new game at turn 0. Throws on a bad map or setup.
    pub fn new(map_str: &str, resource_str: Option<String>, setup_json: &str) -> Result<Game, JsError> {
        let setup: SetupJson = serde_json::from_str(setup_json).map_err(js)?;
        let map = Map::parse(map_str, resource_str.as_deref()).map_err(js)?;

        let mut settings = GameSettings::default_for(setup.players.len());
        if let Some(v) = setup.victory_percent {
            settings.victory_percent = v;
        }
        if let Some(v) = setup.starting_treasury {
            settings.starting_treasury = v;
        }
        if let Some(v) = setup.starting_army {
            settings.starting_army = v;
        }
        if let Some(r) = setup.rules {
            settings.rules = r;
        }
        let players: Vec<PlayerSetup> = setup
            .players
            .iter()
            .map(|p| PlayerSetup {
                color: p.color,
                base_costs: CostTable::from_slice(&p.costs, MISSING_COST),
                start_tiles: p.start_tiles,
            })
            .collect();
        let state = GameState::new(map, settings, &players, setup.seed.unwrap_or(0)).map_err(js)?;
        Ok(Game::from_state(state))
    }

    /// Restores a game saved with `save`.
    pub fn load(bytes: &[u8]) -> Result<Game, JsError> {
        Ok(Game::from_state(GameState::from_bytes(bytes).map_err(js)?))
    }

    pub fn save(&self) -> Vec<u8> {
        self.state.to_bytes()
    }

    pub fn state_hash(&self) -> String {
        format!("{:016x}", self.state.state_hash())
    }

    // ------------------------------------------------------------------ turns

    /// Resolves a turn. `orders_json` is `[[seat, [order, ...]], ...]`, e.g.
    /// `[[0, [{"PlaceCapital": {"tile": 1234}}]]]`. Returns a `TurnJson`.
    pub fn play_turn(&mut self, orders_json: &str) -> Result<String, JsError> {
        let orders: Vec<(Seat, Vec<Order>)> = serde_json::from_str(orders_json).map_err(js)?;
        self.resolve(&orders)
    }

    /// Like `play_turn`, but every seat not listed in `orders_json` is played by the bot
    /// (`engine_core::bot`). Single player sends only its own seat.
    pub fn play_turn_with_bots(&mut self, orders_json: &str) -> Result<String, JsError> {
        let mut orders: Vec<(Seat, Vec<Order>)> = serde_json::from_str(orders_json).map_err(js)?;
        for seat in 0..self.state.player_count() as Seat {
            if !orders.iter().any(|(s, _)| *s == seat) {
                orders.push((seat, engine_core::bot::plan_orders(&self.state, seat)));
            }
        }
        self.resolve(&orders)
    }

    /// The orders the bot would send for `seat` this turn (JSON list), e.g. for debugging.
    pub fn bot_orders(&self, seat: Seat) -> String {
        to_json(&engine_core::bot::plan_orders(&self.state, seat))
    }

    /// Tiles claimed in the last turn, flattened `[seat, tile, ...]` in claim order (for animation).
    pub fn claims(&self) -> Vec<u32> {
        self.last_claims.clone()
    }

    /// Resolves `orders_json` (a list of orders for `seat`) on a copy of the game, as if no other
    /// empire acted. Returns a `PreviewJson`; the tiles go to `preview_claims()`. The game itself
    /// doesn't change.
    pub fn preview(&mut self, seat: Seat, orders_json: &str) -> Result<String, JsError> {
        let orders: Vec<Order> = serde_json::from_str(orders_json).map_err(js)?;
        let outcome = apply_turn(&self.state, &[(seat, orders)]).map_err(js)?;
        self.preview_claims = outcome
            .events
            .iter()
            .filter_map(|e| match e {
                Event::TileClaimed { seat: s, tile } if *s == seat => Some(*tile),
                _ => None,
            })
            .collect();
        let reports = outcome.reports.into_iter().filter(|r| r.seat == seat).collect();
        Ok(to_json(&PreviewJson { reports, tiles_claimed: self.preview_claims.len() }))
    }

    pub fn preview_claims(&self) -> Vec<u32> {
        self.preview_claims.clone()
    }

    // ------------------------------------------------------------------ reading

    pub fn width(&self) -> usize {
        self.state.map().width()
    }

    pub fn height(&self) -> usize {
        self.state.map().height()
    }

    pub fn turn(&self) -> u32 {
        self.state.turn()
    }

    pub fn is_over(&self) -> bool {
        self.state.is_over()
    }

    pub fn winners(&self) -> Vec<u8> {
        self.state.winners().to_vec()
    }

    /// `{ victoryPercent, rules }` for display.
    pub fn rules_json(&self) -> String {
        let settings = self.state.settings();
        to_json(&RulesJson { victory_percent: settings.victory_percent, rules: &settings.rules })
    }

    /// One `EmpireJson` per seat.
    pub fn empires_json(&self) -> String {
        let snapshots = EconomySnapshot::collect(&self.state);
        let rules = &self.state.settings().rules;
        let empires: Vec<EmpireJson> = self
            .state
            .empires()
            .iter()
            .map(|e| {
                let s = &snapshots[e.seat as usize];
                EmpireJson {
                    seat: e.seat,
                    color: e.color,
                    treasury: e.treasury,
                    income: if e.eliminated { 0 } else { rules::income(rules, s) },
                    army: e.army,
                    army_income: if e.eliminated { 0 } else { rules::army_income(rules, s) },
                    army_cap: rules::army_cap(rules, s),
                    land_tiles: s.land_tiles,
                    land_share: land_share(&self.state, &[e.seat]),
                    avg_control: s.land_control.checked_div(s.land_tiles).unwrap_or(0) as u32,
                    capital_tile: e.capital_city.and_then(|id| self.state.city(id)).map(|c| c.tile),
                    cities: s.cities,
                    eliminated: e.eliminated,
                }
            })
            .collect();
        to_json(&empires)
    }

    /// `seat`'s diplomacy: its relation with every other empire, its alliance, the proposals it
    /// sent or received, and changes that take effect next turn.
    pub fn diplomacy_json(&self, seat: Seat) -> String {
        let s = &self.state;
        if s.empire(seat).is_none() {
            return "null".into();
        }
        let relations: Vec<RelationJson> = s
            .empires()
            .iter()
            .filter(|e| e.seat != seat)
            .map(|e| {
                let pair = s.pair(seat, e.seat);
                RelationJson {
                    seat: e.seat,
                    relation: match s.relation(seat, e.seat) {
                        Relation::Peace => "peace",
                        Relation::War => "war",
                        Relation::Alliance => "alliance",
                    },
                    war_since: pair.at_war.then_some(pair.war_since),
                    truce_until: (pair.truce_until > s.turn()).then_some(pair.truce_until),
                    eliminated: e.eliminated,
                }
            })
            .collect();
        let involves = |a: Seat, b: Seat| a == seat || b == seat;
        let proposals: Vec<&Proposal> = s.proposals().iter().filter(|p| involves(p.from, p.to)).collect();
        let pending: Vec<&PendingChange> = s
            .pending_changes()
            .iter()
            .filter(|c| match **c {
                PendingChange::War { by, target } => involves(by, target),
                PendingChange::Peace { a, b } | PendingChange::Alliance { a, b } => involves(a, b),
            })
            .collect();
        let settings = s.settings();
        to_json(&DiplomacyJson {
            turn: s.turn(),
            alliance: s.alliance_members(seat),
            max_alliance_size: settings.max_alliance_size,
            relations,
            proposals,
            pending,
        })
    }

    /// All cities as `CityJson`.
    pub fn cities_json(&self) -> String {
        let cities: Vec<CityJson> = self
            .state
            .cities()
            .iter()
            .map(|c| CityJson {
                id: c.id,
                tile: c.tile,
                owner: c.owner,
                level: c.level,
                is_capital: self.state.empire(c.owner).is_some_and(|e| e.capital_city == Some(c.id)),
            })
            .collect();
        to_json(&cities)
    }

    /// `TileJson` for one tile, or `null` if out of bounds.
    pub fn tile_json(&self, tile: usize) -> String {
        let map = self.state.map();
        if tile >= map.len() {
            return "null".into();
        }
        to_json(&TileJson {
            terrain: map.terrain(tile).to_char(),
            resource: map.resource(tile).to_char(),
            resource_value: map.resource(tile).value(),
            owner: self.state.owner(tile),
            city: self.state.city_at(tile).map(|c| c.id),
            control: self.state.control(tile),
        })
    }

    // ------------------------------------------------------------------ rendering

    pub fn render_terrain(&mut self) {
        let tiles = self.state.map().tiles();
        self.terrain_buffer
            .par_iter_mut()
            .zip(tiles.par_iter())
            .for_each(|(pixel, &terrain)| *pixel = terrain_color(terrain));
    }

    pub fn terrain_ptr(&self) -> *const u32 {
        self.terrain_buffer.as_ptr()
    }

    /// Owned tiles in their empire's colour, neutral tiles transparent.
    pub fn render_ownership(&mut self) {
        let colors: Vec<u32> = self.state.empires().iter().map(|e| e.color).collect();
        let state = &self.state;
        self.ownership_buffer.par_iter_mut().enumerate().for_each(|(tile, pixel)| {
            *pixel = state.owner(tile).map_or(0, |seat| colors[seat as usize]);
        });
    }

    pub fn ownership_ptr(&self) -> *const u32 {
        self.ownership_buffer.as_ptr()
    }

    /// Zone of control of owned tiles: red (low) → yellow → green (full); neutral transparent.
    pub fn render_control(&mut self) {
        let control = self.state.control_map();
        let state = &self.state;
        self.control_buffer.par_iter_mut().enumerate().for_each(|(tile, pixel)| {
            *pixel = if state.owner(tile).is_some() { control_color(control[tile]) } else { 0 };
        });
    }

    pub fn control_ptr(&self) -> *const u32 {
        self.control_buffer.as_ptr()
    }

    /// Relations as seen by `selected`: its own land blue, its allies green, empires at war with
    /// it red, everyone else grey; neutral transparent. Pixels are 0xAABBGGRR.
    pub fn render_diplomacy(&mut self, selected: Seat) {
        const SELECTED: u32 = 0xffff_8a2f; // #2f8aff
        const ALLY: u32 = 0xff4c_cc2e; // #2ecc4c
        const WAR: u32 = 0xff3b_3bff; // #ff3b3b
        const OTHER: u32 = 0xff80_8080; // #808080
        let state = &self.state;
        let colors: Vec<u32> = (0..state.player_count() as Seat)
            .map(|seat| {
                if state.empire(selected).is_none() {
                    OTHER
                } else if seat == selected {
                    SELECTED
                } else {
                    match state.relation(selected, seat) {
                        Relation::Alliance => ALLY,
                        Relation::War => WAR,
                        Relation::Peace => OTHER,
                    }
                }
            })
            .collect();
        self.diplomacy_buffer.par_iter_mut().enumerate().for_each(|(tile, pixel)| {
            *pixel = state.owner(tile).map_or(0, |seat| colors[seat as usize]);
        });
    }

    pub fn diplomacy_ptr(&self) -> *const u32 {
        self.diplomacy_buffer.as_ptr()
    }

    /// Median control per grid cell of `cell × cell` tiles, row-major with
    /// `ceil(width / cell)` columns; 255 = no owned tile in the cell.
    /// The border part of `seat` from tile `a` to tile `b`: both ends snap to the nearest border
    /// tile, then the shortest path along the border. Empty if an end isn't near the border or
    /// the ends are on separate borders.
    pub fn border_segment(&self, seat: Seat, a: usize, b: usize) -> Vec<u32> {
        engine_core::border::border_segment(&self.state, seat, a, b).unwrap_or_default()
    }

    /// All border tiles of `seat` (owned tiles touching a tile it doesn't own).
    pub fn border_tiles(&self, seat: Seat) -> Vec<u32> {
        engine_core::border::border_tiles(&self.state, seat)
    }

    /// Border tiles of every empire (owned tiles touching a tile with a different owner).
    pub fn all_border_tiles(&self) -> Vec<u32> {
        engine_core::border::all_border_tiles(&self.state)
    }

    pub fn control_grid(&self, cell: usize) -> Vec<u8> {
        engine_core::control::control_grid(&self.state, cell)
    }
}

impl Game {
    fn from_state(state: GameState) -> Game {
        let size = state.map().len();
        let mut game = Game {
            state,
            terrain_buffer: vec![0xFF000000; size],
            ownership_buffer: vec![0; size],
            control_buffer: vec![0; size],
            diplomacy_buffer: vec![0; size],
            last_claims: Vec::new(),
            preview_claims: Vec::new(),
        };
        game.render_terrain();
        game.render_ownership();
        game
    }
}

/// 0xAABBGGRR for a control value: 0 red, 50 yellow, 100 green.
fn control_color(control: u8) -> u32 {
    let c = u32::from(control.min(100));
    let (r, g) = if c <= 50 { (255, c * 255 / 50) } else { ((100 - c) * 255 / 50, 255) };
    0xFF00_0000 | (40 << 16) | (g << 8) | r
}

impl Game {
    fn resolve(&mut self, orders: &[(Seat, Vec<Order>)]) -> Result<String, JsError> {
        let outcome = apply_turn(&self.state, orders).map_err(js)?;

        self.last_claims.clear();
        let mut events = Vec::new();
        for event in &outcome.events {
            match event {
                Event::TileClaimed { seat, tile } => {
                    self.last_claims.push(u32::from(*seat));
                    self.last_claims.push(*tile);
                }
                // Captures animate like claims; their count is in the `Expanded` report, so the
                // (possibly thousands of) per-tile events aren't sent to JS.
                Event::TileCaptured { seat, tile, .. } => {
                    self.last_claims.push(u32::from(*seat));
                    self.last_claims.push(*tile);
                }
                other => events.push(other),
            }
        }
        let json = to_json(&TurnJson {
            turn: outcome.state.turn(),
            reports: &outcome.reports,
            events,
            tiles_claimed: self.last_claims.len() / 2,
            winners: outcome.state.winners(),
        });
        self.state = outcome.state;
        Ok(json)
    }
}

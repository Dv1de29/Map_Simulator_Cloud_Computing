//! The authoritative multiplayer game state (MULTYPLAYER.md §4–§5, RUST_IMPLEMENTATION.md step 4).
//!
//! `GameState` is what the server saves to Blob Storage after every turn and loads for the next.
//! Its serialized bytes are canonical: the same state always produces the same bytes, so
//! `state_hash` can be compared across machines and builds.

use serde::{Deserialize, Serialize};
use xxhash_rust::xxh3::xxh3_64;

use crate::{
    cost::CostTable,
    error::EngineError,
    map::Map,
    modifier::{Modifier, effective_costs},
    rules::Rules,
};

/// A player's position in the game, `0..player_count`. Also the index into per-player vectors.
pub type Seat = u8;
pub type CityId = u32;
pub type AllianceId = u8;

/// Maximum empires (seats) in one game: owners are stored as `seat + 1` in a `u8` (0 = neutral).
/// Seats not controlled by a person (pre-placed scenario empires, later bots) count here too.
pub const MAX_EMPIRES: usize = u8::MAX as usize;

/// Maximum **human** players in one multiplayer game. Separate from `MAX_EMPIRES`: it doesn't
/// limit how many empires a game has. Not enforced yet; the multiplayer lobby will use it.
pub const MAX_PLAYERS: usize = 8;

/// Prefix byte of `to_bytes`. Bump it whenever the serialized layout changes.
pub const STATE_FORMAT_VERSION: u8 = 10;

/// Game rules chosen in the lobby; locked once the game starts.
/// Lobby-only values (turn duration, max players) live on the server, not here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameSettings {
    /// Share of liveable tiles (1–100) an empire or alliance needs to win.
    pub victory_percent: u8,
    pub fog_of_war: bool,
    pub allied_vision: bool,
    pub reveal_modifiers: bool,
    /// Turns after a peace treaty during which war can't be declared again.
    pub truce_turns: u32,
    pub proposal_expiry_turns: u32,
    /// Maximum empires in one alliance.
    pub max_alliance_size: u8,
    /// Captured city weight (in %) at which an empire is eliminated. Rule details TBD.
    pub capture_threshold: u32,
    pub starting_treasury: u32,
    pub starting_army: u32,
    /// Economy numbers (income, prices). See `rules.rs`.
    pub rules: Rules,
}

impl GameSettings {
    /// Defaults from the design doc for a game with `players` players.
    pub fn default_for(players: usize) -> GameSettings {
        GameSettings {
            victory_percent: 40,
            fog_of_war: false,
            allied_vision: true,
            reveal_modifiers: false,
            truce_turns: 5,
            proposal_expiry_turns: 3,
            max_alliance_size: (players / 2).max(2) as u8,
            capture_threshold: 100,
            starting_treasury: 100,
            starting_army: 50,
            rules: Rules::default(),
        }
    }

    fn validate(&self) -> Result<(), String> {
        if !(1..=100).contains(&self.victory_percent) {
            return Err(format!("victory_percent must be 1–100, got {}", self.victory_percent));
        }
        if self.max_alliance_size < 1 {
            return Err("max_alliance_size must be at least 1".into());
        }
        if self.capture_threshold == 0 {
            return Err("capture_threshold must be positive".into());
        }
        self.rules.validate()
    }
}

/// What each player chose in the lobby.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerSetup {
    pub color: u32,
    pub base_costs: CostTable,
    /// Tiles (including the capital) the empire starts with when its capital is placed, claimed
    /// cheapest first. `None`: everything within `rules.capital_claim_budget` path cost.
    pub start_tiles: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empire {
    pub seat: Seat,
    pub color: u32,
    /// Chosen in the lobby; fixed for the whole game.
    pub base_costs: CostTable,
    pub modifiers: Vec<Modifier>,
    /// Derived from `base_costs` + active `modifiers`. Not serialized: rebuilt on load.
    #[serde(skip)]
    effective_costs: CostTable,
    pub treasury: u32,
    /// Size of the starting area claimed when the capital is placed (see `PlayerSetup`).
    pub start_tiles: Option<u32>,
    /// Army available for expansion (and, later, war). Capped by `rules::army_cap`.
    pub army: u32,
    pub capital_city: Option<CityId>,
    /// Sum of capture weights (%) of cities lost to enemies.
    pub captured_total: u32,
    pub eliminated: bool,
}

impl Empire {
    pub fn effective_costs(&self) -> &CostTable {
        &self.effective_costs
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct City {
    pub id: CityId,
    pub tile: u32,
    pub owner: Seat,
    pub level: u8,
}

/// Diplomatic state between two empires that aren't in the same alliance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairState {
    pub at_war: bool,
    /// Turn the current war started (meaningful while `at_war`).
    pub war_since: u32,
    /// War can't be declared while `turn < truce_until`.
    pub truce_until: u32,
}

/// What a proposal offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProposalKind {
    Alliance,
    Peace,
}

/// An open offer from one empire to another, answered with `Order::RespondProposal`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub id: u32,
    pub from: Seat,
    pub to: Seat,
    pub kind: ProposalKind,
    /// Turn it was made; it can be answered from the next turn and expires after
    /// `proposal_expiry_turns`.
    pub turn: u32,
}

/// A diplomatic change decided this turn that takes effect at the start of the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PendingChange {
    War { by: Seat, target: Seat },
    Peace { a: Seat, b: Seat },
    Alliance { a: Seat, b: Seat },
}

/// The relation between two empires, derived from alliance membership and `PairState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Peace,
    War,
    Alliance,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameState {
    map: Map,
    /// Per tile: 0 = neutral, otherwise `seat + 1`.
    owners: Vec<u8>,
    /// Per tile: path cost from the owner's territory origin; `u32::MAX` = unowned.
    dist: Vec<u32>,
    /// Indexed by seat.
    empires: Vec<Empire>,
    cities: Vec<City>,
    next_city_id: CityId,
    /// `players × players` matrix, symmetric; `pairs[a * players + b]`.
    pairs: Vec<PairState>,
    /// Indexed by seat. Members of the same alliance are allied with each other; alliance is
    /// derived from this, never stored in `pairs`, so the two can't disagree.
    alliances: Vec<Option<AllianceId>>,
    /// Open proposals, oldest first.
    proposals: Vec<Proposal>,
    next_proposal_id: u32,
    /// Diplomatic changes that take effect at the start of the next turn.
    pending: Vec<PendingChange>,
    settings: GameSettings,
    turn: u32,
    seed: u64,
    /// Seats that won. Empty while the game is running.
    winners: Vec<Seat>,
    /// Zone of control per tile (0–100). Derived from ownership, capitals and cities; not
    /// serialized, rebuilt on load and during `apply_turn` (see `control.rs`).
    #[serde(skip)]
    control: Vec<u8>,
}

impl GameState {
    /// A fresh game at turn 0 with no capitals placed yet.
    pub fn new(
        map: Map,
        settings: GameSettings,
        players: &[PlayerSetup],
        seed: u64,
    ) -> Result<GameState, EngineError> {
        if players.is_empty() || players.len() > MAX_EMPIRES {
            return Err(EngineError::InvalidSetup(format!(
                "a game needs 1–{MAX_EMPIRES} empires, got {}",
                players.len()
            )));
        }
        settings.validate().map_err(EngineError::InvalidSetup)?;

        let n = players.len();
        let size = map.len();
        let empires = players
            .iter()
            .enumerate()
            .map(|(seat, p)| Empire {
                seat: seat as Seat,
                color: p.color,
                base_costs: p.base_costs,
                modifiers: Vec::new(),
                effective_costs: p.base_costs,
                treasury: settings.starting_treasury,
                army: settings.starting_army,
                start_tiles: p.start_tiles,
                capital_city: None,
                captured_total: 0,
                eliminated: false,
            })
            .collect();

        let mut state = GameState {
            map,
            owners: vec![0; size],
            dist: vec![u32::MAX; size],
            empires,
            cities: Vec::new(),
            next_city_id: 0,
            pairs: vec![PairState::default(); n * n],
            alliances: vec![None; n],
            proposals: Vec::new(),
            next_proposal_id: 0,
            pending: Vec::new(),
            settings,
            turn: 0,
            seed,
            winners: Vec::new(),
            control: vec![0; size],
        };
        state.recompute_effective_costs();
        Ok(state)
    }

    // ------------------------------------------------------------------ reading

    pub fn map(&self) -> &Map {
        &self.map
    }

    pub fn settings(&self) -> &GameSettings {
        &self.settings
    }

    pub fn turn(&self) -> u32 {
        self.turn
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn player_count(&self) -> usize {
        self.empires.len()
    }

    pub fn empires(&self) -> &[Empire] {
        &self.empires
    }

    pub fn empire(&self, seat: Seat) -> Option<&Empire> {
        self.empires.get(seat as usize)
    }

    pub fn cities(&self) -> &[City] {
        &self.cities
    }

    pub fn city(&self, id: CityId) -> Option<&City> {
        self.cities.iter().find(|c| c.id == id)
    }

    /// The city standing on `tile`, if any.
    pub fn city_at(&self, tile: usize) -> Option<&City> {
        self.cities.iter().find(|c| c.tile as usize == tile)
    }

    /// Seats that won; empty while the game is running.
    pub fn winners(&self) -> &[Seat] {
        &self.winners
    }

    pub fn is_over(&self) -> bool {
        !self.winners.is_empty()
    }

    /// Owner of a tile, or `None` if neutral.
    pub fn owner(&self, tile: usize) -> Option<Seat> {
        self.owners[tile].checked_sub(1)
    }

    /// Zone of control of a tile, 0–100 (0 for neutral tiles).
    pub fn control(&self, tile: usize) -> u8 {
        self.control[tile]
    }

    pub fn control_map(&self) -> &[u8] {
        &self.control
    }

    /// Path cost recorded for an owned tile; `u32::MAX` if unowned.
    pub fn dist(&self, tile: usize) -> u32 {
        self.dist[tile]
    }

    pub fn alliance(&self, seat: Seat) -> Option<AllianceId> {
        self.alliances[seat as usize]
    }

    pub fn pair(&self, a: Seat, b: Seat) -> PairState {
        self.pairs[a as usize * self.player_count() + b as usize]
    }

    pub fn proposals(&self) -> &[Proposal] {
        &self.proposals
    }

    pub fn pending_changes(&self) -> &[PendingChange] {
        &self.pending
    }

    /// Members of `seat`'s alliance (including itself), or just `[seat]`.
    pub fn alliance_members(&self, seat: Seat) -> Vec<Seat> {
        match self.alliance(seat) {
            Some(id) => (0..self.player_count() as Seat).filter(|&s| self.alliance(s) == Some(id)).collect(),
            None => vec![seat],
        }
    }

    /// Diplomatic relation between two different empires.
    pub fn relation(&self, a: Seat, b: Seat) -> Relation {
        match (self.alliance(a), self.alliance(b)) {
            (Some(x), Some(y)) if x == y => Relation::Alliance,
            _ if self.pair(a, b).at_war => Relation::War,
            _ => Relation::Peace,
        }
    }

}

// Mutators used by turn resolution. Some are only used by later phases (diplomacy, modifiers).
#[allow(dead_code)]
impl GameState {

    pub(crate) fn set_winners(&mut self, winners: Vec<Seat>) {
        self.winners = winners;
    }

    pub(crate) fn set_owner(&mut self, tile: usize, owner: Option<Seat>, dist: u32) {
        self.owners[tile] = owner.map_or(0, |s| s + 1);
        self.dist[tile] = if owner.is_some() { dist } else { u32::MAX };
    }

    pub(crate) fn set_pair(&mut self, a: Seat, b: Seat, pair: PairState) {
        let n = self.player_count();
        self.pairs[a as usize * n + b as usize] = pair;
        self.pairs[b as usize * n + a as usize] = pair;
    }

    pub(crate) fn set_alliance(&mut self, seat: Seat, alliance: Option<AllianceId>) {
        self.alliances[seat as usize] = alliance;
    }

    pub(crate) fn add_proposal(&mut self, from: Seat, to: Seat, kind: ProposalKind) -> u32 {
        let id = self.next_proposal_id;
        self.next_proposal_id += 1;
        self.proposals.push(Proposal { id, from, to, kind, turn: self.turn });
        id
    }

    pub(crate) fn proposals_mut(&mut self) -> &mut Vec<Proposal> {
        &mut self.proposals
    }

    pub(crate) fn pending_mut(&mut self) -> &mut Vec<PendingChange> {
        &mut self.pending
    }

    pub(crate) fn set_city_owner(&mut self, city: CityId, owner: Seat) {
        if let Some(c) = self.cities.iter_mut().find(|c| c.id == city) {
            c.owner = owner;
        }
    }

    /// The lowest alliance id no empire uses.
    pub(crate) fn free_alliance_id(&self) -> AllianceId {
        (0..=AllianceId::MAX).find(|id| !self.alliances.contains(&Some(*id))).unwrap_or(AllianceId::MAX)
    }

    pub(crate) fn add_city(&mut self, tile: u32, owner: Seat, level: u8) -> CityId {
        let id = self.next_city_id;
        self.next_city_id += 1;
        self.cities.push(City { id, tile, owner, level });
        id
    }

    pub(crate) fn empire_mut(&mut self, seat: Seat) -> &mut Empire {
        &mut self.empires[seat as usize]
    }

    pub(crate) fn add_modifier(&mut self, seat: Seat, modifier: Modifier) {
        self.empires[seat as usize].modifiers.push(modifier);
        self.recompute_effective_costs();
    }

    /// Rebuilds the zone of control from ownership, capitals and cities.
    pub(crate) fn recompute_control(&mut self) {
        self.control = crate::control::compute(self);
    }

    pub(crate) fn advance_turn(&mut self) {
        self.turn += 1;
        self.recompute_effective_costs();
    }

    /// Rebuilds every empire's effective costs from base costs and active modifiers.
    pub(crate) fn recompute_effective_costs(&mut self) {
        let turn = self.turn;
        for empire in &mut self.empires {
            empire.effective_costs = effective_costs(&empire.base_costs, &empire.modifiers, turn);
        }
    }
}

impl GameState {

    /// Canonical binary form: a format-version byte followed by the postcard encoding.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = vec![STATE_FORMAT_VERSION];
        bytes.extend(postcard::to_stdvec(self).expect("GameState is always serializable"));
        bytes
    }

    /// Loads a state saved with `to_bytes`, checks it is internally consistent, and rebuilds
    /// derived data.
    pub fn from_bytes(bytes: &[u8]) -> Result<GameState, EngineError> {
        let (&version, body) = bytes
            .split_first()
            .ok_or_else(|| EngineError::InvalidState("empty input".into()))?;
        if version != STATE_FORMAT_VERSION {
            return Err(EngineError::InvalidState(format!(
                "format version {version}, expected {STATE_FORMAT_VERSION}"
            )));
        }
        let mut state: GameState = postcard::from_bytes(body)
            .map_err(|e| EngineError::InvalidState(format!("can't decode: {e}")))?;
        state.validate().map_err(EngineError::InvalidState)?;
        state.recompute_effective_costs();
        state.recompute_control();
        Ok(state)
    }

    /// Fingerprint of the whole state (xxHash3 of `to_bytes`). Equal states have equal hashes on
    /// every machine and build.
    pub fn state_hash(&self) -> u64 {
        xxh3_64(&self.to_bytes())
    }

    /// Checks every invariant a loaded state must satisfy, so turn logic can index freely.
    fn validate(&self) -> Result<(), String> {
        self.map.check_consistent()?;
        let n = self.empires.len();
        let size = self.map.len();

        if n == 0 || n > MAX_EMPIRES {
            return Err(format!("{n} empires, expected 1–{MAX_EMPIRES}"));
        }
        self.settings.validate()?;
        if self.owners.len() != size || self.dist.len() != size {
            return Err("ownership data doesn't match the map size".into());
        }
        if let Some(&bad) = self.owners.iter().find(|&&o| o as usize > n) {
            return Err(format!("tile owner {bad} but only {n} players"));
        }
        if self.pairs.len() != n * n || self.alliances.len() != n {
            return Err("diplomacy data doesn't match the player count".into());
        }
        for a in 0..n {
            if self.pairs[a * n + a] != PairState::default() {
                return Err(format!("seat {a} has a relation with itself"));
            }
            for b in 0..n {
                if self.pairs[a * n + b] != self.pairs[b * n + a] {
                    return Err(format!("relation between seats {a} and {b} isn't symmetric"));
                }
            }
        }
        for (i, empire) in self.empires.iter().enumerate() {
            if empire.seat as usize != i {
                return Err(format!("empire at index {i} has seat {}", empire.seat));
            }
            if let Some(capital) = empire.capital_city {
                if !self.cities.iter().any(|c| c.id == capital && c.owner as usize == i) {
                    return Err(format!("seat {i}'s capital {capital} isn't one of its cities"));
                }
            }
        }
        for p in &self.proposals {
            if p.from as usize >= n || p.to as usize >= n || p.from == p.to || p.id >= self.next_proposal_id {
                return Err(format!("proposal {} is invalid", p.id));
            }
        }
        for change in &self.pending {
            let (a, b) = match *change {
                PendingChange::War { by, target } => (by, target),
                PendingChange::Peace { a, b } | PendingChange::Alliance { a, b } => (a, b),
            };
            if a as usize >= n || b as usize >= n || a == b {
                return Err("pending diplomatic change has invalid seats".into());
            }
        }
        if let Some(&bad) = self.winners.iter().find(|&&s| s as usize >= n) {
            return Err(format!("winner seat {bad} but only {n} players"));
        }
        for (i, city) in self.cities.iter().enumerate() {
            if city.owner as usize >= n || city.tile as usize >= size {
                return Err(format!("city {} has an invalid owner or tile", city.id));
            }
            if city.id >= self.next_city_id || self.cities[..i].iter().any(|c| c.id == city.id) {
                return Err(format!("city id {} is invalid or duplicated", city.id));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        modifier::ModifierSource,
        terrain::Terrain,
    };

    const COSTS: CostTable = CostTable::new([999, 25, 10, 15, 80, 60, 20, 100]);

    fn players(n: usize) -> Vec<PlayerSetup> {
        (0..n)
            .map(|i| PlayerSetup { color: 0xFF000000 | i as u32, base_costs: COSTS, start_tiles: None })
            .collect()
    }

    fn sample_state() -> GameState {
        let map = Map::parse("PPPW\nPMFW\nDDPI", Some("g...\n..w.\n...."))
            .unwrap();
        let mut state = GameState::new(map, GameSettings::default_for(3), &players(3), 42).unwrap();
        state.set_owner(0, Some(0), 0);
        state.set_owner(1, Some(0), 15);
        state.set_owner(11, Some(2), 0);
        let city = state.add_city(0, 0, 1);
        state.empire_mut(0).capital_city = Some(city);
        state.set_pair(0, 2, PairState { at_war: true, war_since: 0, truce_until: 0 });
        state.set_alliance(0, Some(1));
        state.set_alliance(1, Some(1));
        state.add_modifier(
            1,
            Modifier {
                source: ModifierSource::Resource(crate::Resource::Gold),
                terrain: Terrain::Mountain,
                add_flat: 0,
                add_pct: -50,
                expires_turn: None,
            },
        );
        state.recompute_control();
        state
    }

    #[test]
    fn new_game_starts_empty() {
        let state = GameState::new(
            Map::parse("PP", None).unwrap(),
            GameSettings::default_for(2),
            &players(2),
            7,
        )
        .unwrap();
        assert_eq!(state.turn(), 0);
        assert_eq!(state.player_count(), 2);
        assert_eq!(state.owner(0), None);
        assert_eq!(state.relation(0, 1), Relation::Peace);
        assert_eq!(state.empire(1).unwrap().effective_costs(), &COSTS);
    }

    #[test]
    fn new_rejects_bad_setup() {
        let map = || Map::parse("PP", None).unwrap();
        assert!(matches!(
            GameState::new(map(), GameSettings::default_for(0), &[], 0),
            Err(EngineError::InvalidSetup(_))
        ));
        assert!(matches!(
            GameState::new(map(), GameSettings::default_for(MAX_EMPIRES + 1), &players(MAX_EMPIRES + 1), 0),
            Err(EngineError::InvalidSetup(_))
        ));
        // The most a game can hold works, including saving and loading.
        let big = GameState::new(map(), GameSettings::default_for(MAX_EMPIRES), &players(MAX_EMPIRES), 0).unwrap();
        assert_eq!(GameState::from_bytes(&big.to_bytes()).unwrap().player_count(), MAX_EMPIRES);
        let mut settings = GameSettings::default_for(2);
        settings.victory_percent = 0;
        assert!(matches!(
            GameState::new(map(), settings, &players(2), 0),
            Err(EngineError::InvalidSetup(_))
        ));
    }

    #[test]
    fn default_alliance_size_is_half_the_players_minimum_two() {
        assert_eq!(GameSettings::default_for(2).max_alliance_size, 2);
        assert_eq!(GameSettings::default_for(6).max_alliance_size, 3);
        assert_eq!(GameSettings::default_for(7).max_alliance_size, 3);
    }

    #[test]
    fn relations_are_derived_from_alliances_and_pairs() {
        let state = sample_state();
        assert_eq!(state.relation(0, 1), Relation::Alliance);
        assert_eq!(state.relation(1, 0), Relation::Alliance);
        assert_eq!(state.relation(0, 2), Relation::War);
        assert_eq!(state.relation(2, 0), Relation::War);
        assert_eq!(state.relation(1, 2), Relation::Peace);
    }

    #[test]
    fn ownership_encoding() {
        let state = sample_state();
        assert_eq!(state.owner(0), Some(0));
        assert_eq!(state.owner(11), Some(2));
        assert_eq!(state.owner(5), None);
        assert_eq!(state.dist(1), 15);
        assert_eq!(state.dist(5), u32::MAX);
    }

    #[test]
    fn effective_costs_follow_modifiers_and_turns() {
        let mut state = sample_state();
        assert_eq!(state.empire(1).unwrap().effective_costs().get(Terrain::Mountain), 40);
        assert_eq!(state.empire(0).unwrap().effective_costs().get(Terrain::Mountain), 80);

        state.add_modifier(
            0,
            Modifier {
                source: ModifierSource::Event(1),
                terrain: Terrain::Plain,
                add_flat: 10,
                add_pct: 0,
                expires_turn: Some(1),
            },
        );
        assert_eq!(state.empire(0).unwrap().effective_costs().get(Terrain::Plain), 25);
        state.advance_turn();
        assert_eq!(state.empire(0).unwrap().effective_costs().get(Terrain::Plain), 15);
    }

    #[test]
    fn round_trip_preserves_state_and_hash() {
        let state = sample_state();
        let bytes = state.to_bytes();
        let loaded = GameState::from_bytes(&bytes).unwrap();
        assert_eq!(loaded, state); // includes rebuilt effective costs
        assert_eq!(loaded.state_hash(), state.state_hash());
        assert_eq!(loaded.to_bytes(), bytes);
    }

    #[test]
    fn hash_changes_when_state_changes() {
        let state = sample_state();
        let mut changed = state.clone();
        changed.set_owner(5, Some(1), 30);
        assert_ne!(changed.state_hash(), state.state_hash());

        let mut changed = state.clone();
        changed.advance_turn();
        assert_ne!(changed.state_hash(), state.state_hash());
    }

    #[test]
    fn hash_is_stable_across_builds() {
        // Golden value: if this fails, the serialized layout or the rules changed. If the change
        // is intended, bump STATE_FORMAT_VERSION when the layout changed and update this value.
        assert_eq!(sample_state().state_hash(), GOLDEN_HASH);
    }

    const GOLDEN_HASH: u64 = 2039925231769179542;

    #[test]
    fn from_bytes_rejects_bad_input() {
        let bytes = sample_state().to_bytes();

        assert!(matches!(GameState::from_bytes(&[]), Err(EngineError::InvalidState(_))));

        let mut wrong_version = bytes.clone();
        wrong_version[0] = STATE_FORMAT_VERSION + 1;
        assert!(matches!(
            GameState::from_bytes(&wrong_version),
            Err(EngineError::InvalidState(_))
        ));

        assert!(matches!(
            GameState::from_bytes(&bytes[..bytes.len() / 2]),
            Err(EngineError::InvalidState(_))
        ));
    }

    #[test]
    fn from_bytes_rejects_inconsistent_state() {
        let mut state = sample_state();
        state.owners[3] = 9; // owner seat that doesn't exist
        assert!(matches!(
            GameState::from_bytes(&state.to_bytes()),
            Err(EngineError::InvalidState(_))
        ));

        let mut state = sample_state();
        state.pairs[1] = PairState { at_war: true, war_since: 0, truce_until: 0 }; // 0→1 war but not 1→0
        assert!(matches!(
            GameState::from_bytes(&state.to_bytes()),
            Err(EngineError::InvalidState(_))
        ));

        let mut state = sample_state();
        state.empire_mut(1).capital_city = Some(0); // city 0 belongs to seat 0
        assert!(matches!(
            GameState::from_bytes(&state.to_bytes()),
            Err(EngineError::InvalidState(_))
        ));
    }
}

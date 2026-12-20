//! Deterministic game rules for Empire Simulation Map.
//!
//! This crate has no browser or platform dependencies, so the same rules run in the browser
//! (through `engine-wasm`), on the server, and in native tests. Rules for code in this crate:
//! integer maths only, no iteration over hash maps, no threads, no logging.
//! See RUST_IMPLEMENTATION.md at the repository root.

pub mod border;
pub mod bot;
pub mod control;
pub mod cost;
mod diplomacy;
pub mod error;
mod expansion;
pub mod map;
pub mod modifier;
pub mod order;
pub mod pathfinding;
pub mod resource;
pub mod rules;
pub mod state;
pub mod terrain;
pub mod turn;
pub mod world;

pub use cost::{CostTable, MISSING_COST, step_cost};
pub use error::EngineError;
pub use map::Map;
pub use modifier::{Modifier, ModifierSource, effective_costs};
pub use order::{Event, MAX_ORDERS_PER_TURN, Order, OrderEffect, OrderReport, Rejection, Stance};
pub use rules::{EconomySnapshot, Rules};
pub use pathfinding::distance_map;
pub use resource::Resource;
pub use state::{
    AllianceId, City, CityId, Empire as PlayerEmpire, GameSettings, GameState, MAX_EMPIRES, MAX_PLAYERS, PairState,
    PendingChange, PlayerSetup, Proposal, ProposalKind, Relation, STATE_FORMAT_VERSION, Seat,
};
pub use terrain::Terrain;
pub use turn::{TurnOutcome, apply_turn, land_share};
pub use world::{Empire, World};

/// Default movement cost per terrain, indexed by `Terrain`.
pub const INITIAL_COSTS: CostTable = CostTable::new([
    9999, // 0: Unknown (impassable anyway, see `step_cost`)
    25,   // 1: Water
    10,   // 2: River
    15,   // 3: Plain
    80,   // 4: Mountain
    60,   // 5: Desert
    20,   // 6: Forest
    100,  // 7: Ice
]);

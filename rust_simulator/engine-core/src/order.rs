//! What players submit each turn (orders) and what resolving a turn reports back
//! (per-order results and a chronological event list). MULTYPLAYER.md §4.

use serde::{Deserialize, Serialize};

use crate::state::{CityId, Seat};

/// Most orders one empire may submit in a turn; extra orders are rejected.
pub const MAX_ORDERS_PER_TURN: usize = 64;

/// One action a player queues for the turn. Tiles are map indices (`y * width + x`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    /// Place the empire's capital. Only valid while the empire has none.
    PlaceCapital { tile: u32 },
    /// Spend up to `budget` gold claiming neutral tiles, growing toward `target`.
    Expand { target: u32, budget: u32 },
    /// Build a city on a tile of your territory.
    BuildCity { tile: u32 },
}

/// Why an order was not carried out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rejection {
    OutOfBounds,
    NotLiveable,
    TileOwned { owner: Seat },
    NotYourTile,
    CityExists,
    NoCapital,
    AlreadyHasCapital,
    NotEnoughGold,
    ZeroBudget,
    TooManyOrders,
    Eliminated,
}

/// What an order achieved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderEffect {
    CapitalPlaced { city: CityId },
    CityBuilt { city: CityId, gold_spent: u32 },
    /// `budget` is what was available after earlier orders; `gold_spent <= budget`.
    Expanded { budget: u32, gold_spent: u32, tiles_claimed: u32 },
}

/// The result of one submitted order, identified by seat and position in that seat's list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderReport {
    pub seat: Seat,
    pub index: u32,
    pub result: Result<OrderEffect, Rejection>,
}

/// Something that happened during the turn, in the order it happened. The client replays these
/// to animate the turn (e.g. tiles appear in claim order).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    Income { seat: Seat, amount: u32 },
    CapitalPlaced { seat: Seat, tile: u32, city: CityId },
    CityBuilt { seat: Seat, tile: u32, city: CityId },
    TileClaimed { seat: Seat, tile: u32 },
    /// The game ended; these seats won.
    Victory { seats: Vec<Seat> },
}

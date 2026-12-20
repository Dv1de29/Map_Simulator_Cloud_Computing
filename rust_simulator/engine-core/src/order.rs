//! What players submit each turn (orders) and what resolving a turn reports back
//! (per-order results and a chronological event list). MULTYPLAYER.md §4.

use serde::{Deserialize, Serialize};

use crate::state::{CityId, ProposalKind, Seat};

/// Most orders one empire may submit in a turn; extra orders are rejected.
pub const MAX_ORDERS_PER_TURN: usize = 64;

/// One action a player queues for the turn. Tiles are map indices (`y * width + x`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    /// Place the empire's capital. Only valid while the empire has none.
    PlaceCapital { tile: u32 },
    /// Mark a part of your border for this turn. Every tile must be one of your border tiles
    /// (`border::is_border`). Parts last one turn; `Expand` grows from the Attack parts.
    SetBorder { tiles: Vec<u32>, stance: Stance },
    /// Spend up to `budget` gold claiming neutral tiles, cheapest first, growing only from this
    /// turn's Attack border parts. Stops when the budget is spent or nothing more can be claimed.
    /// At most one per turn.
    Expand { budget: u32 },
    /// Build a city on a tile of your territory.
    BuildCity { tile: u32 },
    /// Declare war on `target`. Fighting starts next turn (Attack borders can then capture its
    /// tiles). Not allowed against allies or during a truce.
    DeclareWar { target: Seat },
    /// Offer `target` an alliance (joining your alliance, or theirs). It answers from next turn;
    /// an accepted alliance takes effect the turn after the answer.
    ProposeAlliance { target: Seat },
    /// Offer peace to an empire you're at war with. Accepted peace starts a truce.
    ProposePeace { target: Seat },
    /// Accept or reject a proposal made to you.
    RespondProposal { proposal: u32, accept: bool },
}

/// What a border part is meant to do this turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stance {
    /// `Expand` grows from this part; it can capture tiles of empires you're at war with.
    Attack,
    /// Defends these tiles: enemies pay more to capture them (`rules::capture_price`).
    Hold,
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
    /// Expanding needs at least some army.
    NoArmy,
    ZeroBudget,
    /// A `SetBorder` tile isn't one of your border tiles.
    NotBorderTile { tile: u32 },
    /// A `SetBorder` order with no tiles, or more than `border::MAX_BORDER_PART_TILES`.
    BadBorderSize,
    /// `Expand` without any Attack border part this turn.
    NoAttackBorder,
    /// A second `Expand` order in the same turn.
    DuplicateExpand,
    TooManyOrders,
    Eliminated,
    /// The target empire doesn't exist, is you, or was eliminated.
    InvalidTarget,
    AlreadyAtWar,
    NotAtWar,
    /// War can't be declared during a truce after peace.
    InTruce { until: u32 },
    /// You're allied (or already allied) with the target.
    Allied,
    /// The same offer is already open (or a war declaration is already pending).
    AlreadyProposed,
    /// The alliance would exceed `max_alliance_size`, or both empires are in different alliances.
    AllianceFull,
    /// No open proposal with that id was made to you before this turn.
    ProposalNotFound,
}

/// What an order achieved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderEffect {
    CapitalPlaced { city: CityId },
    CityBuilt { city: CityId, gold_spent: u32 },
    BorderSet { stance: Stance, tiles: u32 },
    /// `budget` is what was available after earlier orders; `gold_spent <= budget`.
    /// `tiles_captured` of the claimed tiles were taken from enemies.
    Expanded { budget: u32, gold_spent: u32, army_spent: u32, tiles_claimed: u32, tiles_captured: u32 },
    WarDeclared { target: Seat },
    ProposalSent { proposal: u32 },
    ProposalAnswered { accepted: bool },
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
    /// Gold and army collected. `army_lost` is army above the cap, discarded.
    Income { seat: Seat, amount: u32, army: u32, army_lost: u32 },
    CapitalPlaced { seat: Seat, tile: u32, city: CityId },
    CityBuilt { seat: Seat, tile: u32, city: CityId },
    TileClaimed { seat: Seat, tile: u32 },
    /// An enemy tile was taken (in claim order, like `TileClaimed`).
    TileCaptured { seat: Seat, from: Seat, tile: u32 },
    CityCaptured { seat: Seat, from: Seat, city: CityId },
    /// `seat`'s capital was lost; its capital is now `city`.
    CapitalMoved { seat: Seat, city: CityId },
    /// `seat` lost its last city: its remaining land became neutral.
    Eliminated { seat: Seat },
    WarDeclared { by: Seat, target: Seat },
    /// A declared war (or other pending change) took effect.
    WarStarted { a: Seat, b: Seat },
    PeaceMade { a: Seat, b: Seat },
    AllianceFormed { a: Seat, b: Seat },
    ProposalMade { proposal: u32, from: Seat, to: Seat, kind: ProposalKind },
    ProposalAnswered { proposal: u32, from: Seat, to: Seat, kind: ProposalKind, accepted: bool },
    ProposalExpired { proposal: u32, from: Seat, to: Seat, kind: ProposalKind },
    /// The game ended; these seats won.
    Victory { seats: Vec<Seat> },
}

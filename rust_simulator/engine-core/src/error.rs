use std::fmt;

/// Everything that can go wrong when the engine is given bad input.
/// Engine functions return this instead of panicking, so bad player input can never crash a turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineError {
    /// A terrain map that is empty or not rectangular.
    InvalidMap(String),
    /// A grid (e.g. resources) whose dimensions don't match the map's.
    DimensionMismatch {
        expected: (usize, usize),
        found: (usize, usize),
    },
    /// Coordinates outside the map.
    OutOfBounds { x: usize, y: usize },
    /// A capital on a tile that can't be owned (water or unknown).
    NotLiveable { x: usize, y: usize },
    /// A capital on a tile another empire already owns.
    TileOwned { x: usize, y: usize, owner: u32 },
    /// A cost settings list with the wrong number of entries.
    InvalidSettings { expected: usize, found: usize },
    /// An empire id that doesn't exist.
    UnknownEmpire(u32),
    /// Invalid parameters for creating a game (players, settings).
    InvalidSetup(String),
    /// A saved game state that can't be loaded: corrupt, wrong format version, or inconsistent.
    InvalidState(String),
    /// Turn input that can't be resolved at all: unknown or repeated seat, or a finished game.
    /// (Individual bad orders are rejected in the turn report instead.)
    InvalidTurn(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::InvalidMap(reason) => write!(f, "invalid map: {reason}"),
            EngineError::DimensionMismatch { expected, found } => write!(
                f,
                "grid is {}x{} but the map is {}x{}",
                found.0, found.1, expected.0, expected.1
            ),
            EngineError::OutOfBounds { x, y } => write!(f, "tile ({x}, {y}) is outside the map"),
            EngineError::NotLiveable { x, y } => {
                write!(f, "tile ({x}, {y}) can't be owned (water or unknown terrain)")
            }
            EngineError::TileOwned { x, y, owner } => {
                write!(f, "tile ({x}, {y}) is already owned by empire {owner}")
            }
            EngineError::InvalidSettings { expected, found } => {
                write!(f, "expected {expected} cost settings, got {found}")
            }
            EngineError::UnknownEmpire(id) => write!(f, "empire {id} doesn't exist"),
            EngineError::InvalidSetup(reason) => write!(f, "invalid game setup: {reason}"),
            EngineError::InvalidState(reason) => write!(f, "invalid game state: {reason}"),
            EngineError::InvalidTurn(reason) => write!(f, "invalid turn: {reason}"),
        }
    }
}

impl std::error::Error for EngineError {}

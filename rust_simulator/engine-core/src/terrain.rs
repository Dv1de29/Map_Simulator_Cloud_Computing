use serde::{Deserialize, Serialize};

/// A map tile's terrain. The discriminant doubles as the index into cost tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum Terrain {
    Unknown = 0,
    Water = 1,
    River = 2,
    Plain = 3,
    Mountain = 4,
    Desert = 5,
    Forest = 6,
    Ice = 7,
}

impl Terrain {
    /// Number of terrain types, i.e. the length of a cost table.
    pub const COUNT: usize = 8;

    /// Every terrain type, in index order.
    pub const ALL: [Terrain; Terrain::COUNT] = [
        Terrain::Unknown,
        Terrain::Water,
        Terrain::River,
        Terrain::Plain,
        Terrain::Mountain,
        Terrain::Desert,
        Terrain::Forest,
        Terrain::Ice,
    ];

    pub fn from_u8(val: u8) -> Terrain {
        match val {
            1 => Terrain::Water,
            2 => Terrain::River,
            3 => Terrain::Plain,
            4 => Terrain::Mountain,
            5 => Terrain::Desert,
            6 => Terrain::Forest,
            7 => Terrain::Ice,
            _ => Terrain::Unknown,
        }
    }

    pub fn from_char(c: char) -> Terrain {
        match c {
            'W' => Terrain::Water,
            'R' => Terrain::River,
            'P' => Terrain::Plain,
            'M' => Terrain::Mountain,
            'D' => Terrain::Desert,
            'F' => Terrain::Forest,
            'I' => Terrain::Ice,
            _ => Terrain::Unknown,
        }
    }

    pub fn to_char(self) -> char {
        match self {
            Terrain::Water => 'W',
            Terrain::River => 'R',
            Terrain::Plain => 'P',
            Terrain::Mountain => 'M',
            Terrain::Desert => 'D',
            Terrain::Forest => 'F',
            Terrain::Ice => 'I',
            Terrain::Unknown => '?',
        }
    }

    /// Index into a cost table.
    pub fn index(self) -> usize {
        self as usize
    }

    /// Whether an empire can own this tile.
    pub fn is_liveable(self) -> bool {
        !matches!(self, Terrain::Water | Terrain::Unknown)
    }

    /// Water-like tiles; moving between watery and non-watery tiles costs a penalty.
    pub fn is_watery(self) -> bool {
        matches!(self, Terrain::Water | Terrain::River)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_round_trip() {
        for c in ['W', 'R', 'P', 'M', 'D', 'F', 'I'] {
            assert_eq!(Terrain::from_char(c).to_char(), c);
        }
        assert_eq!(Terrain::from_char('x'), Terrain::Unknown);
    }

    #[test]
    fn u8_round_trip() {
        for v in 0..Terrain::COUNT as u8 {
            assert_eq!(Terrain::from_u8(v) as u8, v);
        }
    }

    #[test]
    fn liveable_and_watery() {
        assert!(!Terrain::Water.is_liveable());
        assert!(!Terrain::Unknown.is_liveable());
        assert!(Terrain::River.is_liveable());
        assert!(Terrain::River.is_watery());
        assert!(!Terrain::Plain.is_watery());
    }
}

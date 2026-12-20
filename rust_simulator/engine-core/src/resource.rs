use serde::{Deserialize, Serialize};

/// A resource that can sit on a liveable tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum Resource {
    None = 0,
    Gold = 1,
    Silver = 2,
    Gems = 3,
    Coal = 4,
    Cows = 5,
    Wheat = 6,
    Fish = 7,
    Silk = 8,
    Spices = 9,
    Wine = 10,
}

impl Resource {
    pub fn from_u8(val: u8) -> Resource {
        match val {
            1 => Resource::Gold,
            2 => Resource::Silver,
            3 => Resource::Gems,
            4 => Resource::Coal,
            5 => Resource::Cows,
            6 => Resource::Wheat,
            7 => Resource::Fish,
            8 => Resource::Silk,
            9 => Resource::Spices,
            10 => Resource::Wine,
            _ => Resource::None,
        }
    }

    pub fn to_u8(self) -> u8 {
        self as u8
    }

    /// Characters used in resource map files:
    /// g=Gold, s=Silver, *=Gems, c=Coal, C=Cows, w=Wheat, f=Fish, S=Silk, !=Spices, v=Wine, anything else=None
    pub fn from_char(c: char) -> Resource {
        match c {
            'g' => Resource::Gold,
            's' => Resource::Silver,
            '*' => Resource::Gems,
            'c' => Resource::Coal,
            'C' => Resource::Cows,
            'w' => Resource::Wheat,
            'f' => Resource::Fish,
            'S' => Resource::Silk,
            '!' => Resource::Spices,
            'v' => Resource::Wine,
            _ => Resource::None,
        }
    }

    pub fn to_char(self) -> char {
        match self {
            Resource::Gold => 'g',
            Resource::Silver => 's',
            Resource::Gems => '*',
            Resource::Coal => 'c',
            Resource::Cows => 'C',
            Resource::Wheat => 'w',
            Resource::Fish => 'f',
            Resource::Silk => 'S',
            Resource::Spices => '!',
            Resource::Wine => 'v',
            Resource::None => '.',
        }
    }

    /// Economic value of the resource.
    pub fn value(self) -> u32 {
        match self {
            Resource::Gold => 100,
            Resource::Silver => 70,
            Resource::Gems => 150,
            Resource::Coal => 70,
            Resource::Cows => 30,
            Resource::Wheat => 20,
            Resource::Fish => 25,
            Resource::Silk => 80,
            Resource::Spices => 90,
            Resource::Wine => 40,
            Resource::None => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_round_trip() {
        for v in 0..=10u8 {
            let r = Resource::from_u8(v);
            assert_eq!(r.to_u8(), v);
            assert_eq!(Resource::from_char(r.to_char()), r);
        }
    }
}

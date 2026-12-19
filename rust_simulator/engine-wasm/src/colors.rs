//! Pixel colours for the canvas layers, in little-endian `0xAABBGGRR` format.

use engine_core::{Resource, Terrain};

pub fn terrain_color(terrain: Terrain) -> u32 {
    match terrain {
        Terrain::Water => 0xFFDB9538,
        Terrain::River => 0xFFE0C040,
        Terrain::Plain => 0xFF408035,
        Terrain::Mountain => 0xFF606060,
        Terrain::Desert => 0xFF60C0F0,
        Terrain::Forest => 0xFF225510,
        Terrain::Ice => 0xFFFAFAFA,
        Terrain::Unknown => 0xFF000000,
    }
}

pub fn resource_color(resource: Resource) -> u32 {
    match resource {
        Resource::Gold => 0xFF00D7FF,   // #FFD700
        Resource::Silver => 0xFFC0C0C0, // #C0C0C0
        Resource::Gems => 0xFFD670DA,   // #DA70D6 (Orchid)
        Resource::Coal => 0xFF4F4F2F,   // #2F4F4F (Dark Slate Grey)
        Resource::Cows => 0xFF2D52A0,   // #A0522D (Sienna)
        Resource::Wheat => 0xFFB3DEF5,  // #F5DEB3 (Wheat)
        Resource::Fish => 0xFFEEEEAF,   // #AFEEEE (Pale Turquoise)
        Resource::Silk => 0xFFB469FF,   // #FF69B4 (Hot Pink)
        Resource::Spices => 0xFF1E69D2, // #D2691E (Chocolate)
        Resource::Wine => 0xFF000080,   // #800000 (Maroon)
        Resource::None => 0x00000000,   // Transparent
    }
}

/// Maps `t` in 0.0..=1.0 to a heat-map colour: red (close) → yellow → green → cyan → dark blue (far).
pub fn heat_map_color(t: f32) -> u32 {
    let (r, g, b): (u32, u32, u32);
    let a: u32 = 0xFF;

    if t < 0.25 {
        // Red to Yellow
        let seg = t / 0.25;
        r = 255;
        g = (255.0 * seg) as u32;
        b = 0;
    } else if t < 0.5 {
        // Yellow to Green
        let seg = (t - 0.25) / 0.25;
        r = (255.0 * (1.0 - seg)) as u32;
        g = 255;
        b = 0;
    } else if t < 0.75 {
        // Green to Cyan
        let seg = (t - 0.5) / 0.25;
        r = 0;
        g = 255;
        b = (255.0 * seg) as u32;
    } else {
        // Cyan to Dark Blue (blue fades from 255 to 139)
        let seg = (t - 0.75) / 0.25;
        r = 0;
        g = (255.0 * (1.0 - seg)) as u32;
        b = (255.0 - (116.0 * seg)) as u32;
    }

    (a << 24) | (b << 16) | (g << 8) | r
}

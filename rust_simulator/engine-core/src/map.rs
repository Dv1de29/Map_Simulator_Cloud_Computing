use crate::{resource::Resource, terrain::Terrain};

/// The static part of the world: terrain and resources on a `width × height` grid.
/// Tiles are stored row by row; tile `(x, y)` is at index `y * width + x`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Map {
    width: usize,
    height: usize,
    pub(crate) tiles: Vec<Terrain>,
    pub(crate) resources: Vec<Resource>,
}

impl Map {
    /// Parses a terrain map (one character per tile, one line per row) and an optional resource map.
    /// Empty lines are ignored; the width is taken from the first line.
    pub fn parse(map_str: &str, resource_str: Option<&str>) -> Map {
        let lines: Vec<&str> = map_str.lines().filter(|l| !l.is_empty()).collect();
        let height = lines.len();
        let width = if height > 0 { lines[0].trim().len() } else { 0 };
        let size = width * height;

        let mut tiles = Vec::with_capacity(size);
        for line in lines {
            for c in line.trim().chars() {
                tiles.push(Terrain::from_char(c));
            }
        }

        let resources = match resource_str {
            Some(data) => parse_grid(data, Resource::from_char, size, Resource::None),
            None => vec![Resource::None; size],
        };

        Map { width, height, tiles, resources }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// Number of tiles.
    pub fn len(&self) -> usize {
        self.width * self.height
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn tiles(&self) -> &[Terrain] {
        &self.tiles
    }

    pub fn resources(&self) -> &[Resource] {
        &self.resources
    }

    pub fn terrain(&self, index: usize) -> Terrain {
        self.tiles[index]
    }

    pub fn resource(&self, index: usize) -> Resource {
        self.resources[index]
    }

    /// Map editor: change one tile's terrain.
    pub fn set_terrain(&mut self, index: usize, terrain: Terrain) {
        self.tiles[index] = terrain;
    }

    /// Map editor: change one tile's resource.
    pub fn set_resource(&mut self, index: usize, resource: Resource) {
        self.resources[index] = resource;
    }

    /// Loads only resource data. Ignored if its dimensions differ from the map's.
    pub fn import_resources(&mut self, resource_data: &str) {
        let lines: Vec<&str> = resource_data.lines().filter(|l| !l.is_empty()).collect();
        let height = lines.len();
        let width = if height > 0 { lines[0].trim().len() } else { 0 };

        if self.width != width || self.height != height {
            return;
        }

        for line in lines {
            for c in line.trim().chars() {
                self.resources.push(Resource::from_char(c));
            }
        }
    }

    /// Terrain in map-file format: one character per tile, one line per row.
    pub fn terrain_to_string(&self) -> String {
        grid_to_string(self.width, self.height, |i| self.tiles[i].to_char())
    }

    /// Resources in map-file format: one character per tile, one line per row.
    pub fn resources_to_string(&self) -> String {
        grid_to_string(self.width, self.height, |i| self.resources[i].to_char())
    }
}

fn grid_to_string(width: usize, height: usize, char_at: impl Fn(usize) -> char) -> String {
    let mut output = String::with_capacity(width * height + height);
    for y in 0..height {
        for x in 0..width {
            output.push(char_at(y * width + x));
        }
        output.push('\n');
    }
    output
}

/// Parses a character grid into a vector of `fixed_size` cells.
pub(crate) fn parse_grid<T: Clone>(
    data: &str,
    parser: impl Fn(char) -> T,
    fixed_size: usize,
    default: T,
) -> Vec<T> {
    let lines: Vec<&str> = data.lines().filter(|l| !l.is_empty()).collect();
    let height = lines.len();
    let width = if height > 0 { lines[0].trim().len() } else { 0 };
    let size = width * height;

    if size != fixed_size {
        return vec![default; size];
    }

    let mut result = Vec::with_capacity(size);
    for line in lines {
        for c in line.trim().chars() {
            result.push(parser(c));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dimensions_and_tiles() {
        let map = Map::parse("WPM\nFDI\n", None);
        assert_eq!((map.width(), map.height()), (3, 2));
        assert_eq!(map.terrain(0), Terrain::Water);
        assert_eq!(map.terrain(5), Terrain::Ice);
        assert!(map.resources().iter().all(|&r| r == Resource::None));
    }

    #[test]
    fn ignores_empty_lines_and_whitespace() {
        let map = Map::parse("\n PP \n\nMM\n", None);
        assert_eq!((map.width(), map.height()), (2, 2));
    }

    #[test]
    fn terrain_and_resources_round_trip() {
        let terrain = "WPM\nFDI\n";
        let resources = ".g*\nCw!\n";
        let map = Map::parse(terrain, Some(resources));
        assert_eq!(map.terrain_to_string(), terrain);
        assert_eq!(map.resources_to_string(), resources);
    }
}

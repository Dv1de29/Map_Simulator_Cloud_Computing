use serde::{Deserialize, Serialize};

use crate::{error::EngineError, resource::Resource, terrain::Terrain};

/// The static part of the world: terrain and resources on a `width × height` grid.
/// Tiles are stored row by row; tile `(x, y)` is at index `y * width + x`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Map {
    width: usize,
    height: usize,
    pub(crate) tiles: Vec<Terrain>,
    pub(crate) resources: Vec<Resource>,
}

impl Map {
    /// Parses a terrain map (one character per tile, one line per row) and an optional resource
    /// map of the same size. Blank lines and surrounding whitespace are ignored.
    ///
    /// Errors if the map is empty or not rectangular, or if the resource map's size differs.
    pub fn parse(map_str: &str, resource_str: Option<&str>) -> Result<Map, EngineError> {
        let (width, height, tiles) = parse_grid(map_str, Terrain::from_char)
            .map_err(|reason| EngineError::InvalidMap(reason))?;
        if tiles.is_empty() {
            return Err(EngineError::InvalidMap("map is empty".into()));
        }

        let mut map = Map {
            width,
            height,
            resources: vec![Resource::None; tiles.len()],
            tiles,
        };
        if let Some(data) = resource_str {
            map.import_resources(data)?;
        }
        Ok(map)
    }

    /// Checks the invariants of a map that didn't come from `parse` (e.g. deserialized).
    pub(crate) fn check_consistent(&self) -> Result<(), String> {
        let size = self.width * self.height;
        if size == 0 {
            return Err("map is empty".into());
        }
        if self.tiles.len() != size || self.resources.len() != size {
            return Err(format!(
                "map is {}x{} but has {} tiles and {} resources",
                self.width,
                self.height,
                self.tiles.len(),
                self.resources.len()
            ));
        }
        Ok(())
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

    /// Tile index of `(x, y)`, or `OutOfBounds`.
    pub fn index_of(&self, x: usize, y: usize) -> Result<usize, EngineError> {
        if x < self.width && y < self.height {
            Ok(y * self.width + x)
        } else {
            Err(EngineError::OutOfBounds { x, y })
        }
    }

    /// The orthogonal neighbours of tile `index` that lie on the map, always in the order
    /// up, down, left, right (the order matters for determinism).
    pub fn neighbors(&self, index: usize) -> impl Iterator<Item = usize> + use<> {
        let (w, h) = (self.width, self.height);
        let (x, y) = (index % w, index / w);
        [
            (y > 0).then(|| index - w),
            (y + 1 < h).then(|| index + w),
            (x > 0).then(|| index - 1),
            (x + 1 < w).then(|| index + 1),
        ]
        .into_iter()
        .flatten()
    }

    /// Map editor: change one tile's terrain.
    pub fn set_terrain(&mut self, index: usize, terrain: Terrain) {
        self.tiles[index] = terrain;
    }

    /// Map editor: change one tile's resource.
    pub fn set_resource(&mut self, index: usize, resource: Resource) {
        self.resources[index] = resource;
    }

    /// Replaces all resources from a resource map. The map is left unchanged on error.
    pub fn import_resources(&mut self, resource_data: &str) -> Result<(), EngineError> {
        let (width, height, resources) = parse_grid(resource_data, Resource::from_char)
            .map_err(|reason| EngineError::InvalidMap(format!("resource map: {reason}")))?;
        if (width, height) != (self.width, self.height) {
            return Err(EngineError::DimensionMismatch {
                expected: (self.width, self.height),
                found: (width, height),
            });
        }
        self.resources = resources;
        Ok(())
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

/// Parses a character grid into `(width, height, cells)`. Blank lines are skipped and each line is
/// trimmed. Errors (with a human-readable reason) if the rows have different lengths.
fn parse_grid<T>(data: &str, parser: impl Fn(char) -> T) -> Result<(usize, usize, Vec<T>), String> {
    let rows: Vec<&str> = data
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let height = rows.len();
    let width = rows.first().map_or(0, |r| r.chars().count());

    let mut cells = Vec::with_capacity(width * height);
    for (row, line) in rows.iter().enumerate() {
        let len = line.chars().count();
        if len != width {
            return Err(format!(
                "row {} has {len} tiles, expected {width} (rows must all be the same length)",
                row + 1
            ));
        }
        cells.extend(line.chars().map(&parser));
    }
    Ok((width, height, cells))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dimensions_and_tiles() {
        let map = Map::parse("WPM\nFDI\n", None).unwrap();
        assert_eq!((map.width(), map.height()), (3, 2));
        assert_eq!(map.terrain(0), Terrain::Water);
        assert_eq!(map.terrain(5), Terrain::Ice);
        assert!(map.resources().iter().all(|&r| r == Resource::None));
    }

    #[test]
    fn ignores_empty_lines_and_whitespace() {
        let map = Map::parse("\n PP \n\nMM\n", None).unwrap();
        assert_eq!((map.width(), map.height()), (2, 2));
    }

    #[test]
    fn neighbors_in_fixed_order_and_clipped() {
        // 3x3 grid, indices:
        // 0 1 2
        // 3 4 5
        // 6 7 8
        let map = Map::parse("PPP\nPPP\nPPP", None).unwrap();
        assert_eq!(map.neighbors(4).collect::<Vec<_>>(), vec![1, 7, 3, 5]);
        assert_eq!(map.neighbors(0).collect::<Vec<_>>(), vec![3, 1]);
        assert_eq!(map.neighbors(8).collect::<Vec<_>>(), vec![5, 7]);
        assert_eq!(map.neighbors(2).collect::<Vec<_>>(), vec![5, 1]);
    }

    #[test]
    fn terrain_and_resources_round_trip() {
        let terrain = "WPM\nFDI\n";
        let resources = ".g*\nCw!\n";
        let map = Map::parse(terrain, Some(resources)).unwrap();
        assert_eq!(map.terrain_to_string(), terrain);
        assert_eq!(map.resources_to_string(), resources);
    }

    #[test]
    fn rejects_ragged_and_empty_maps() {
        assert!(matches!(Map::parse("PPP\nPP\n", None), Err(EngineError::InvalidMap(_))));
        assert!(matches!(Map::parse("", None), Err(EngineError::InvalidMap(_))));
        assert!(matches!(Map::parse("\n  \n", None), Err(EngineError::InvalidMap(_))));
    }

    #[test]
    fn rejects_resources_of_the_wrong_size() {
        // Regression: a mismatched resource map used to produce a resource vector of the wrong length.
        let err = Map::parse("PPP\nPPP", Some("..\n..")).unwrap_err();
        assert_eq!(err, EngineError::DimensionMismatch { expected: (3, 2), found: (2, 2) });
    }

    #[test]
    fn import_resources_replaces_instead_of_appending() {
        // Regression: import used to append, doubling the vector and hiding the new resources.
        let mut map = Map::parse("PP\nPP", None).unwrap();
        map.import_resources("g.\n.w").unwrap();
        assert_eq!(map.resources().len(), 4);
        assert_eq!(map.resources_to_string(), "g.\n.w\n");
        map.import_resources("..\n.!").unwrap();
        assert_eq!(map.resources_to_string(), "..\n.!\n");
    }

    #[test]
    fn failed_import_leaves_resources_unchanged() {
        let mut map = Map::parse("PP", Some("g.")).unwrap();
        assert!(map.import_resources("ggg").is_err());
        assert_eq!(map.resources_to_string(), "g.\n");
    }

    #[test]
    fn accepts_windows_line_endings() {
        let map = Map::parse("PW\r\nMF\r\n", None).unwrap();
        assert_eq!((map.width(), map.height()), (2, 2));
    }
}

//! Borders: an empire's border tiles, and the border part between two points.
//!
//! A *border tile* is a tile an empire owns that touches (orthogonally) a tile it doesn't own:
//! neutral land, another empire, or water. Players mark parts of their border each turn with a
//! stance (`Order::SetBorder`); `Expand` grows only from the parts marked Attack.

use std::collections::VecDeque;

use crate::state::{GameState, Seat};

/// Most tiles one border part may contain.
pub const MAX_BORDER_PART_TILES: usize = 4096;

/// How far (in tiles, Chebyshev) a drag end may be from the border and still snap to it.
pub const BORDER_SNAP_TILES: usize = 3;

/// Whether `tile` is one of `seat`'s border tiles.
pub fn is_border(state: &GameState, seat: Seat, tile: usize) -> bool {
    tile < state.map().len()
        && state.owner(tile) == Some(seat)
        && state.map().neighbors(tile).any(|n| state.owner(n) != Some(seat))
}

/// All of `seat`'s border tiles, in map order.
pub fn border_tiles(state: &GameState, seat: Seat) -> Vec<u32> {
    (0..state.map().len()).filter(|&t| is_border(state, seat, t)).map(|t| t as u32).collect()
}

/// Border tiles of every empire, in map order: owned tiles touching a tile with a different
/// owner (another empire, neutral land or water). One pass over the map.
pub fn all_border_tiles(state: &GameState) -> Vec<u32> {
    (0..state.map().len())
        .filter(|&t| {
            let owner = state.owner(t);
            owner.is_some() && state.map().neighbors(t).any(|n| state.owner(n) != owner)
        })
        .map(|t| t as u32)
        .collect()
}

/// The border tile of `seat` nearest to `tile` within `radius` tiles (Chebyshev square, nearest by
/// straight-line distance, ties to the lower index), or `None`.
pub fn snap_to_border(state: &GameState, seat: Seat, tile: usize, radius: usize) -> Option<usize> {
    let map = state.map();
    if tile >= map.len() {
        return None;
    }
    let (w, h) = (map.width(), map.height());
    let (x, y) = (tile % w, tile / w);
    let mut best: Option<(usize, usize)> = None; // (distance², tile)
    for ny in y.saturating_sub(radius)..=(y + radius).min(h - 1) {
        for nx in x.saturating_sub(radius)..=(x + radius).min(w - 1) {
            let t = ny * w + nx;
            if !is_border(state, seat, t) {
                continue;
            }
            let d = nx.abs_diff(x).pow(2) + ny.abs_diff(y).pow(2);
            if best.is_none_or(|b| (d, t) < b) {
                best = Some((d, t));
            }
        }
    }
    best.map(|(_, t)| t)
}

/// The border part from `a` to `b`: both ends snap to `seat`'s border (within
/// `BORDER_SNAP_TILES`), then the shortest path between them walking over border tiles
/// (8-connected; on a closed border, the shorter way round). `None` if an end isn't near the
/// border or the ends are on separate borders (e.g. two islands).
pub fn border_segment(state: &GameState, seat: Seat, a: usize, b: usize) -> Option<Vec<u32>> {
    let start = snap_to_border(state, seat, a, BORDER_SNAP_TILES)?;
    let end = snap_to_border(state, seat, b, BORDER_SNAP_TILES)?;
    let map = state.map();
    let (w, h) = (map.width(), map.height());

    // Breadth-first search; neighbours in a fixed order so the path is deterministic.
    let mut previous = vec![u32::MAX; map.len()];
    previous[start] = start as u32;
    let mut queue = VecDeque::from([start]);
    while let Some(tile) = queue.pop_front() {
        if tile == end {
            break;
        }
        let (x, y) = ((tile % w) as isize, (tile / w) as isize);
        for (dx, dy) in [(0, -1), (0, 1), (-1, 0), (1, 0), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                continue;
            }
            let n = ny as usize * w + nx as usize;
            if previous[n] == u32::MAX && is_border(state, seat, n) {
                previous[n] = tile as u32;
                queue.push_back(n);
            }
        }
    }
    if previous[end] == u32::MAX {
        return None;
    }
    let mut path = vec![end as u32];
    let mut tile = end;
    while tile != start {
        tile = previous[tile] as usize;
        path.push(tile as u32);
    }
    path.reverse();
    path.truncate(MAX_BORDER_PART_TILES);
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cost::CostTable,
        map::Map,
        state::{GameSettings, PlayerSetup},
    };

    /// A state where seat 0 owns the tiles marked `#` in `owned` (same shape as the map).
    fn owned(map: &str, owned: &str) -> GameState {
        let mut settings = GameSettings::default_for(1);
        settings.victory_percent = 100;
        let setups = [PlayerSetup { color: 0, base_costs: CostTable::new([999, 25, 10, 15, 80, 60, 20, 100]), start_tiles: None }];
        let mut state = GameState::new(Map::parse(map, None).unwrap(), settings, &setups, 1).unwrap();
        for (i, c) in owned.chars().filter(|c| !c.is_whitespace()).enumerate() {
            if c == '#' {
                state.set_owner(i, Some(0), 0);
            }
        }
        state
    }

    const MAP: &str = "PPPPP\nPPPPP\nPPPPP\nPPPPP\nPPPPP";
    const BLOCK: &str = ".....\n.###.\n.###.\n.###.\n.....";

    #[test]
    fn all_borders_include_every_empire_and_edges_between_them() {
        let mut settings = GameSettings::default_for(2);
        settings.victory_percent = 100;
        let costs = CostTable::new([999, 25, 10, 15, 80, 60, 20, 100]);
        let setups = [
            PlayerSetup { color: 0, base_costs: costs, start_tiles: None },
            PlayerSetup { color: 1, base_costs: costs, start_tiles: None },
        ];
        let mut state = GameState::new(Map::parse("PPPP\nPPPP\nPPPP", None).unwrap(), settings, &setups, 1).unwrap();
        // Seat 0: column 0 (0, 4, 8) and tile 5; seat 1: tile 6. Tile 5 is enclosed except by 6.
        for t in [0, 4, 8, 1, 5, 9] {
            state.set_owner(t, Some(0), 0);
        }
        state.set_owner(6, Some(1), 0);
        let all = all_border_tiles(&state);
        let mut expected = border_tiles(&state, 0);
        expected.extend(border_tiles(&state, 1));
        expected.sort_unstable();
        assert_eq!(all, expected);
        assert!(all.contains(&5) && all.contains(&6)); // the edge between the two empires
        assert!(!all.contains(&4)); // interior tile of seat 0
    }

    #[test]
    fn border_tiles_touch_unowned_land() {
        let state = owned(MAP, BLOCK);
        // The 3×3 block's ring is border, its centre (12) isn't.
        assert_eq!(border_tiles(&state, 0), vec![6, 7, 8, 11, 13, 16, 17, 18]);
        assert!(!is_border(&state, 0, 12));
        assert!(!is_border(&state, 0, 0), "not owned");
    }

    #[test]
    fn coast_counts_as_border() {
        let state = owned("PPW\nPPW\nPPW", "##.\n##.\n##.");
        // Every owned land tile next to water is border; the left column touches nothing unowned.
        assert!(is_border(&state, 0, 1));
        assert!(!is_border(&state, 0, 0));
    }

    #[test]
    fn segment_takes_the_shorter_way_round() {
        let state = owned(MAP, BLOCK);
        // From the top-left corner (6) to the top-right corner (8): along the top edge.
        assert_eq!(border_segment(&state, 0, 6, 8), Some(vec![6, 7, 8]));
        // Corner to opposite corner goes round one side (3 steps), never through the centre.
        let path = border_segment(&state, 0, 6, 18).unwrap();
        assert_eq!((path.first(), path.last(), path.len()), (Some(&6), Some(&18), 4));
        assert!(!path.contains(&12));
    }

    #[test]
    fn segment_ends_snap_to_the_nearest_border_tile() {
        let state = owned(MAP, BLOCK);
        // 0 is outside the block, next to corner 6; 4 next to corner 8.
        assert_eq!(border_segment(&state, 0, 0, 4), Some(vec![6, 7, 8]));
    }

    #[test]
    fn segment_needs_both_ends_on_one_border() {
        let state = owned("PPPPPPPPPP\nPPPPPPPPPP", "#........#\n#........#");
        assert_eq!(border_segment(&state, 0, 0, 9), None, "two separate pieces");
        let far = owned(&"P".repeat(20), &format!("#{}", ".".repeat(19)));
        assert_eq!(border_segment(&far, 0, 0, 19), None, "end too far from the border");
    }
}

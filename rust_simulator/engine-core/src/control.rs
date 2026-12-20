//! Zone of control: how firmly an empire holds each of its tiles, 0–100.
//!
//! The capital projects control that falls off with straight-line distance; every other city adds
//! its own (smaller) zone on the same empire's tiles. Contributions add up and are clamped by
//! `rules::clamp_control`. Neutral tiles have 0. All formulas and numbers are in `rules.rs`.
//!
//! Control is *derived* (from ownership, capitals and cities), never saved, so it can't disagree
//! with the state. `GameState` recomputes it after loading and during `apply_turn`.
//!
//! Effects: per-tile income is scaled by control (`rules::income`). Later, capturing tiles will be
//! cheaper where the defender's control is low.
//!
//! Distances are measured in tiles (not path cost) so control doesn't depend on terrain sliders.

use crate::{
    rules::{self, Rules},
    state::GameState,
};

/// Fixed-point scale for distances: 1 tile = `DIST_SCALE` units.
pub const DIST_SCALE: u64 = 1024;

/// Straight-line distance between two tiles in `1 / DIST_SCALE` tiles (integer maths only).
pub fn distance(width: usize, a: usize, b: usize) -> u64 {
    let dx = (a % width).abs_diff(b % width) as u64 * DIST_SCALE;
    let dy = (a / width).abs_diff(b / width) as u64 * DIST_SCALE;
    (dx * dx + dy * dy).isqrt()
}

/// Control of every tile, indexed like the map.
pub(crate) fn compute(state: &GameState) -> Vec<u8> {
    let map = state.map();
    let (width, height) = (map.width(), map.height());
    let rules: &Rules = &state.settings().rules;

    // Capital tile per seat.
    let capitals: Vec<Option<usize>> = state
        .empires()
        .iter()
        .map(|e| e.capital_city.and_then(|id| state.city(id)).map(|c| c.tile as usize))
        .collect();

    // Raw sums before clamping; u32 so several overlapping cities can't overflow.
    let mut raw = vec![0u32; map.len()];
    for (tile, value) in raw.iter_mut().enumerate() {
        if let Some(seat) = state.owner(tile) {
            if let Some(capital) = capitals[seat as usize] {
                *value = rules::capital_control(rules, distance(width, tile, capital));
            }
        }
    }

    // Each non-capital city adds its zone to its owner's tiles within range.
    let range = rules.city_control_range as usize;
    for city in state.cities() {
        if capitals[city.owner as usize] == Some(city.tile as usize) {
            continue;
        }
        let (cx, cy) = (city.tile as usize % width, city.tile as usize / width);
        for y in cy.saturating_sub(range)..=(cy + range).min(height - 1) {
            for x in cx.saturating_sub(range)..=(cx + range).min(width - 1) {
                let tile = y * width + x;
                if state.owner(tile) == Some(city.owner) {
                    let d = distance(width, tile, city.tile as usize);
                    raw[tile] = raw[tile].saturating_add(rules::city_control(rules, city.level, d));
                }
            }
        }
    }

    raw.iter()
        .enumerate()
        .map(|(tile, &value)| if state.owner(tile).is_some() { rules::clamp_control(rules, value) } else { 0 })
        .collect()
}

/// Marks a grid cell that contains no owned tile.
pub const EMPTY_CELL: u8 = u8::MAX;

/// Median control per grid cell of `cell × cell` tiles, row-major
/// (`ceil(width / cell)` columns × `ceil(height / cell)` rows). Only owned tiles count; a cell
/// without any is `EMPTY_CELL`. With an even number of tiles the lower middle value is used, so
/// the result is always the control of an actual tile. For display only.
pub fn control_grid(state: &GameState, cell: usize) -> Vec<u8> {
    let map = state.map();
    let (width, height) = (map.width(), map.height());
    let cell = cell.max(1);
    let (cols, rows) = (width.div_ceil(cell), height.div_ceil(cell));
    let mut grid = vec![EMPTY_CELL; cols * rows];
    let mut counts = [0u32; 101];

    for row in 0..rows {
        for col in 0..cols {
            counts.fill(0);
            let mut total = 0u32;
            for y in row * cell..((row + 1) * cell).min(height) {
                for x in col * cell..((col + 1) * cell).min(width) {
                    let tile = y * width + x;
                    if state.owner(tile).is_some() {
                        counts[usize::from(state.control(tile).min(100))] += 1;
                        total += 1;
                    }
                }
            }
            if total == 0 {
                continue;
            }
            // Lower median: the value at sorted position (total - 1) / 2.
            let middle = (total - 1) / 2;
            let mut seen = 0u32;
            for (value, &count) in counts.iter().enumerate() {
                seen += count;
                if seen > middle {
                    grid[row * cols + col] = value as u8;
                    break;
                }
            }
        }
    }
    grid
}

//! Browser bindings: the JS-facing `World`, pixel buffers, parallel rendering and map-editor brushes.
//! Game rules live in `engine_core`; this crate only adapts them for the frontend.

mod colors;
mod game;

pub use game::Game;

use engine_core::{CostTable, EngineError, MISSING_COST, Resource, Terrain};
use rayon::prelude::*;
use wasm_bindgen::prelude::*;

use colors::{heat_map_color, resource_color, terrain_color};

pub use wasm_bindgen_rayon::init_thread_pool;

#[wasm_bindgen]
pub struct World {
    core: engine_core::World,

    // Canvas layers, one u32 pixel per tile, read by JS through the buffer pointers.
    terrain_buffer: Vec<u32>,
    ownership_buffer: Vec<u32>,
    dist_buffer: Vec<u32>,
    resource_buffer: Vec<u32>,

    /// Output of the last `djisktra_dist_point` call (preview only, not game state).
    dist_map: Vec<u32>,
}

#[wasm_bindgen]
impl World {
    /// Throws if the map is empty or not rectangular, or the resource map's size doesn't match.
    pub fn new(map_str: &str, value_str: Option<String>) -> Result<World, JsError> {
        let core = engine_core::World::new(map_str, value_str.as_deref()).map_err(js_error)?;
        let size = core.map().len();

        let mut world = World {
            core,
            terrain_buffer: vec![0xFF000000; size],
            ownership_buffer: vec![0x00000000; size],
            dist_buffer: vec![0x00000000; size],
            resource_buffer: vec![0x00000000; size],
            dist_map: vec![u32::MAX; size],
        };

        // Render immediately upon creation
        world.render_terrain();
        Ok(world)
    }

    pub fn width(&self) -> usize {
        self.core.width()
    }

    pub fn height(&self) -> usize {
        self.core.height()
    }

    /// Loading just resource data. Throws if its size doesn't match the map.
    pub fn import_resource_data(&mut self, resource_data: String) -> Result<(), JsError> {
        self.core.map_mut().import_resources(&resource_data).map_err(js_error)
    }

    // ---------------------------------------------------------------- rendering

    pub fn get_terrain_buffer_ptr(&self) -> *const u32 {
        self.terrain_buffer.as_ptr()
    }

    pub fn get_ownership_buffer_ptr(&self) -> *const u32 {
        self.ownership_buffer.as_ptr()
    }

    pub fn get_dist_buffer_ptr(&self) -> *const u32 {
        self.dist_buffer.as_ptr()
    }

    pub fn get_resource_buffer_ptr(&self) -> *const u32 {
        self.resource_buffer.as_ptr()
    }

    pub fn render_terrain(&mut self) {
        let tiles = self.core.map().tiles();
        self.terrain_buffer
            .par_iter_mut()
            .zip(tiles.par_iter())
            .for_each(|(pixel, &tile)| *pixel = terrain_color(tile));
    }

    pub fn render_ownership(&mut self) {
        let core = &self.core;
        self.ownership_buffer
            .par_iter_mut()
            .zip(core.owners().par_iter())
            .for_each(|(pixel, &owner_id)| {
                *pixel = if owner_id == 0 {
                    0x00000000
                } else {
                    core.empire_color(owner_id).unwrap_or(0xFFFFFFFF)
                };
            });
    }

    pub fn render_dist_map(&mut self, max_dist_option: Option<u32>) {
        let max_dist_f: f32 = match max_dist_option {
            Some(val) => val as f32,
            None => self
                .dist_map
                .par_iter()
                .filter(|&&d| d != u32::MAX)
                .max()
                .cloned()
                .unwrap_or(1) as f32,
        };

        self.dist_buffer
            .par_iter_mut()
            .zip(self.dist_map.par_iter())
            .for_each(|(pixel, &dist)| {
                *pixel = if dist == u32::MAX {
                    // Unreachable -> transparent
                    0x00000000
                } else {
                    heat_map_color(dist as f32 / max_dist_f)
                };
            });
    }

    pub fn render_resources(&mut self) {
        let resources = self.core.map().resources();
        self.resource_buffer
            .par_iter_mut()
            .zip(resources.par_iter())
            .for_each(|(pixel, &resource)| *pixel = resource_color(resource));
    }

    // ---------------------------------------------------------------- empires

    /// adding an empire capital; returns false (and changes nothing) if the position or settings are invalid
    pub fn add_empire(
        &mut self,
        x: usize,
        y: usize,
        empire_id: u32,
        color: u32,
        size: u32,
        settings: Vec<u32>,
    ) -> bool {
        self.core
            .add_empire(x, y, empire_id, color, size, &settings)
            .is_ok()
    }

    /// updating empire color
    pub fn set_empire_color(&mut self, empire_id: u32, color: u32) {
        self.core.set_empire_color(empire_id, color);
    }

    /// changing empire settings. Throws if the settings length is wrong or the empire doesn't exist.
    pub fn set_empire_settings(&mut self, empire_id: u32, settings: Vec<u32>) -> Result<(), JsError> {
        self.core
            .set_empire_settings(empire_id, &settings)
            .map_err(js_error)
    }

    /// deleting an empire
    pub fn delete_empire(&mut self, empire_id: u32) {
        self.core.delete_empire(empire_id);
    }

    // ---------------------------------------------------------------- simulation

    #[allow(unused_variables)] // `empire_id` is kept for API compatibility with the frontend
    pub fn djisktra_dist_point(
        &mut self,
        start_x: usize,
        start_y: usize,
        empire_id: u32,
        settings: Vec<u32>,
    ) {
        let costs = CostTable::from_slice(&settings, MISSING_COST);
        // An invalid start (outside the map) clears the preview instead of crashing.
        self.dist_map = engine_core::distance_map(self.core.map(), start_x, start_y, &costs)
            .unwrap_or_else(|_| vec![u32::MAX; self.core.map().len()]);
    }

    pub fn auto_grow(&mut self, size: u32, use_resources: bool) {
        self.core.auto_grow(size, use_resources);
    }

    // ---------------------------------------------------------------- map editor

    pub fn paint_terrain_brush(
        &mut self,
        center_x: i32,
        center_y: i32,
        diameter: i32,
        terrain_val: char,
    ) {
        let terrain = Terrain::from_char(terrain_val.to_ascii_uppercase());
        let color = terrain_color(terrain);

        for index in brush_indices(self.core.width(), self.core.height(), center_x, center_y, diameter) {
            self.core.map_mut().set_terrain(index, terrain);
            self.terrain_buffer[index] = color;
        }
    }

    pub fn paint_resource_brush(
        &mut self,
        center_x: i32,
        center_y: i32,
        diameter: i32,
        resource_val: char,
    ) {
        let resource = Resource::from_char(resource_val);
        let color = resource_color(resource);

        for index in brush_indices(self.core.width(), self.core.height(), center_x, center_y, diameter) {
            if !self.core.map().terrain(index).is_liveable() {
                continue;
            }
            self.core.map_mut().set_resource(index, resource);
            self.resource_buffer[index] = color;
        }
    }

    // ---------------------------------------------------------------- export

    pub fn export_map_to_string(&self) -> String {
        self.core.map().terrain_to_string()
    }

    pub fn export_resource_to_string(&self) -> String {
        self.core.map().resources_to_string()
    }
}

fn js_error(err: EngineError) -> JsError {
    JsError::new(&err.to_string())
}

/// Tile indices inside a circular brush of `diameter` centred on `(center_x, center_y)`, clipped to the map.
fn brush_indices(
    width: usize,
    height: usize,
    center_x: i32,
    center_y: i32,
    diameter: i32,
) -> Vec<usize> {
    let (width, height) = (width as i32, height as i32);
    // Integer division keeps the brush centred on the mouse pixel (5 / 2 = 2).
    let radius = diameter / 2;
    let radius_sq = radius * radius;

    let min_x = (center_x - radius).max(0);
    let max_x = (center_x + radius).min(width - 1);
    let min_y = (center_y - radius).max(0);
    let max_y = (center_y + radius).min(height - 1);

    let mut indices = Vec::new();
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let (dx, dy) = (x - center_x, y - center_y);
            if dx * dx + dy * dy <= radius_sq {
                indices.push((y * width + x) as usize);
            }
        }
    }
    indices
}

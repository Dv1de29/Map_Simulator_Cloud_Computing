/** Tunable numbers for the game map. Change behaviour here rather than in the components. */

/** Duration of the end-of-turn claim animation. */
export const ANIMATION_MS = 900;

/** Opacity of the territory / control colours over the terrain. */
export const COLOR_LAYER_OPACITY = 0.7;

/** Fill of tiles the queued orders would claim. */
export const PREVIEW_FILL = 'rgba(255, 255, 255, 0.45)';

/** Smallest on-screen size of a control-grid cell, so its number stays readable. */
export const MIN_GRID_CELL_PX = 10;
/** Allowed grid cell sizes, in tiles; the smallest that is at least MIN_GRID_CELL_PX wins. */
export const GRID_CELL_TILES = [1, 2, 4, 5, 8, 10, 16, 20, 25, 32, 40, 50, 64, 80, 100, 128, 200];
/** Value the engine returns for a grid cell that has no owned tiles. */
export const EMPTY_CELL = 255;

/** Zoom: 1 = whole map fits the frame. The maximum shows a tile at about MAX_TILE_PX pixels. */
export const MAX_TILE_PX = 48;
export const WHEEL_ZOOM_SPEED = 0.0015;
/** Trackpad pinch arrives as ctrl+wheel with small deltas; zoom faster for it. */
export const PINCH_ZOOM_SPEED = 0.01;
export const BUTTON_ZOOM_STEP = 1.5;
/** A press that moves less than this (px) is a click, otherwise a pan. */
export const DRAG_THRESHOLD_PX = 4;

/** Marker sizes on the screen layer, in CSS pixels (constant at every zoom). */
export const ORDER_MARKER_PX = 6;
export const CAPITAL_MARKER_PX = 8;
export const CITY_MARKER_PX = 5;

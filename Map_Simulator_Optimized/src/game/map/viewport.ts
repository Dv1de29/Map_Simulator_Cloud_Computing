/**
 * Pure viewport maths: fitting the map in the frame, zoom/pan limits, and converting between
 * tiles and frame (screen) coordinates. No React here, so it is easy to test and change.
 */
import { MAX_TILE_PX } from './constants';

export interface Size { width: number; height: number }

/** Map placement inside the frame: screen = translate + mapPixel × zoom (mapPixel at zoom 1). */
export interface View { zoom: number; x: number; y: number }

export const FIT_VIEW: View = { zoom: 1, x: 0, y: 0 };

/** Largest size of a `map` (in tiles) that fits `frame` at its exact aspect ratio. */
export function fitSize(map: Size, frame: Size): Size {
    const s = Math.min(frame.width / map.width, frame.height / map.height);
    return { width: Math.floor(map.width * s), height: Math.floor(map.height * s) };
}

/** Deepest zoom: a tile at about MAX_TILE_PX pixels (never below 1). */
export function maxZoomFor(fitted: Size, mapWidth: number): number {
    return Math.max(1, MAX_TILE_PX / (fitted.width / mapWidth));
}

/** Keeps the map on screen: centred along an axis where it's smaller than the frame, otherwise
 *  no empty space past its edges. */
export function clampView(view: View, fitted: Size, frame: Size): View {
    const w = fitted.width * view.zoom;
    const h = fitted.height * view.zoom;
    const x = w <= frame.width ? (frame.width - w) / 2 : Math.min(0, Math.max(frame.width - w, view.x));
    const y = h <= frame.height ? (frame.height - h) / 2 : Math.min(0, Math.max(frame.height - h, view.y));
    return { zoom: view.zoom, x, y };
}

/** Zoom by `factor` keeping the map point under frame position (px, py) fixed. */
export function zoomViewAt(view: View, factor: number, px: number, py: number,
    maxZoom: number, fitted: Size, frame: Size): View {
    const zoom = Math.min(maxZoom, Math.max(1, view.zoom * factor));
    const cx = (px - view.x) / view.zoom;
    const cy = (py - view.y) / view.zoom;
    return clampView({ zoom, x: px - cx * zoom, y: py - cy * zoom }, fitted, frame);
}

export function panView(view: View, dx: number, dy: number, fitted: Size, frame: Size): View {
    return clampView({ zoom: view.zoom, x: view.x + dx, y: view.y + dy }, fitted, frame);
}

/** Tile ↔ frame coordinate conversion for one view. */
export interface Projection {
    view: View;
    mapWidth: number;
    mapHeight: number;
    /** On-screen size of one tile, in CSS pixels. */
    tilePx: number;
    /** Frame position of a tile-space point (tile corners are integers). */
    toScreen(tileX: number, tileY: number): [number, number];
    /** Frame position of the centre of a tile index. */
    tileCentre(tile: number): [number, number];
    /** Tile index under a frame position, or null outside the map. */
    tileAt(px: number, py: number): number | null;
    /** Frame-space bounds of the whole map. */
    mapRight: number;
    mapBottom: number;
}

export function makeProjection(view: View, fitted: Size, mapWidth: number, mapHeight: number): Projection {
    const sx = (fitted.width / mapWidth) * view.zoom;
    const sy = (fitted.height / mapHeight) * view.zoom;
    const toScreen = (tileX: number, tileY: number): [number, number] =>
        [view.x + tileX * sx, view.y + tileY * sy];
    return {
        view,
        mapWidth,
        mapHeight,
        tilePx: sx,
        toScreen,
        tileCentre: tile => toScreen((tile % mapWidth) + 0.5, Math.floor(tile / mapWidth) + 0.5),
        tileAt: (px, py) => {
            const x = Math.floor((px - view.x) / sx);
            const y = Math.floor((py - view.y) / sy);
            if (x < 0 || y < 0 || x >= mapWidth || y >= mapHeight) return null;
            return y * mapWidth + x;
        },
        mapRight: view.x + mapWidth * sx,
        mapBottom: view.y + mapHeight * sy,
    };
}

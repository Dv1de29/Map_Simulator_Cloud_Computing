/**
 * Shared state for everything inside <GameMap>, provided by <MapProvider>:
 * - MapData: the engine handle and map dimensions (changes once per turn at most).
 * - Viewport: frame size, zoom/pan and the tile ↔ screen projection (changes while panning).
 * Split in two so layers that only need the game don't care about the viewport.
 */
import { createContext, useContext, type RefObject } from 'react';
import type { Game } from 'rust_simulator';
import type { Projection, Size, View } from './viewport';

export interface MapData {
    game: Game;
    memory: WebAssembly.Memory;
    width: number;
    height: number;
    /** Bumped whenever the game state changed and layers must be redrawn. */
    revision: number;
}

export interface Viewport {
    /** The element the map is fitted in; <MapViewport> attaches it. */
    frameRef: RefObject<HTMLDivElement | null>;
    /** Frame size and the map's size at zoom 1; null until first measured. */
    frame: Size | null;
    fitted: Size | null;
    view: View;
    maxZoom: number;
    projection: Projection | null;
    /** Zoom by a factor around a frame position. */
    zoomAt(factor: number, px: number, py: number): void;
    /** Zoom by a factor around the frame centre. */
    zoomCentre(factor: number): void;
    panBy(dx: number, dy: number): void;
    fitView(): void;
    /** Tile under a client (window) position, or null outside the map. */
    tileAtClient(clientX: number, clientY: number): number | null;
}

export const MapDataContext = createContext<MapData | null>(null);
export const ViewportContext = createContext<Viewport | null>(null);

export function useMapData(): MapData {
    const value = useContext(MapDataContext);
    if (!value) throw new Error('useMapData must be used inside <MapProvider>');
    return value;
}

export function useViewport(): Viewport {
    const value = useContext(ViewportContext);
    if (!value) throw new Error('useViewport must be used inside <MapProvider>');
    return value;
}

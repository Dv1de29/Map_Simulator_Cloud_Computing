import { useCallback, useMemo, useRef, useState, type ReactNode } from 'react';
import type { Game } from 'rust_simulator';
import { MapDataContext, ViewportContext, type MapData, type Viewport } from './context';
import { useFrameFit } from './hooks/useFrameFit';
import {
    clampView, FIT_VIEW, makeProjection, maxZoomFor, panView, zoomViewAt, type Size, type View,
} from './viewport';

interface MapProviderProps {
    game: Game;
    memory: WebAssembly.Memory;
    revision: number;
    children: ReactNode;
}

/** Owns the map's shared state (engine handle, frame size, zoom/pan) and provides it to the
 *  layers, overlays and controls below it. */
export function MapProvider({ game, memory, revision, children }: MapProviderProps) {
    const width = game.width();
    const height = game.height();
    const mapData = useMemo<MapData>(() => ({ game, memory, width, height, revision }),
        [game, memory, width, height, revision]);

    const frameRef = useRef<HTMLDivElement>(null);
    const [view, setView] = useState<View>(FIT_VIEW);
    // A resized frame resets to the whole map.
    const onFit = useCallback((frame: Size, fitted: Size) => setView(clampView(FIT_VIEW, fitted, frame)), []);
    const { frame, fitted } = useFrameFit(frameRef, width, height, onFit);

    const maxZoom = fitted ? maxZoomFor(fitted, width) : 1;
    const projection = useMemo(() => (fitted ? makeProjection(view, fitted, width, height) : null),
        [view, fitted, width, height]);

    const zoomAt = useCallback((factor: number, px: number, py: number) => {
        if (fitted && frame) setView(v => zoomViewAt(v, factor, px, py, maxZoom, fitted, frame));
    }, [fitted, frame, maxZoom]);

    const zoomCentre = useCallback((factor: number) => {
        if (frame) zoomAt(factor, frame.width / 2, frame.height / 2);
    }, [frame, zoomAt]);

    const panBy = useCallback((dx: number, dy: number) => {
        if (fitted && frame) setView(v => panView(v, dx, dy, fitted, frame));
    }, [fitted, frame]);

    const fitView = useCallback(() => {
        if (fitted && frame) setView(clampView(FIT_VIEW, fitted, frame));
    }, [fitted, frame]);

    const tileAtClient = useCallback((clientX: number, clientY: number) => {
        const el = frameRef.current;
        if (!el || !projection) return null;
        const rect = el.getBoundingClientRect();
        return projection.tileAt(clientX - rect.left, clientY - rect.top);
    }, [projection]);

    const viewport = useMemo<Viewport>(() => ({
        frameRef, frame, fitted, view, maxZoom, projection, zoomAt, zoomCentre, panBy, fitView, tileAtClient,
    }), [frame, fitted, view, maxZoom, projection, zoomAt, zoomCentre, panBy, fitView, tileAtClient]);

    return (
        <MapDataContext.Provider value={mapData}>
            <ViewportContext.Provider value={viewport}>{children}</ViewportContext.Provider>
        </MapDataContext.Provider>
    );
}

import type { ReactNode } from 'react';
import { useViewport } from '../context';
import { usePointerGestures } from '../hooks/usePointerGestures';
import { useWheelZoom } from '../hooks/useWheelZoom';

interface MapViewportProps {
    onTileClick: (tile: number) => void;
    onTileHover: (tile: number | null) => void;
    children: ReactNode;
}

/** The clipped frame the map lives in. Handles wheel zoom, drag/pinch and tile hover/click. */
export function MapViewport({ onTileClick, onTileHover, children }: MapViewportProps) {
    const { frameRef, zoomAt } = useViewport();
    useWheelZoom(frameRef, zoomAt);
    const { dragging, handlers } = usePointerGestures({ onTileClick, onTileHover });

    return (
        <div className={`game-map-frame ${dragging ? 'dragging' : ''}`} ref={frameRef} {...handlers}>
            {children}
        </div>
    );
}

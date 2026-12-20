import type { ReactNode } from 'react';
import { useViewport } from '../context';
import type { BorderDragApi } from '../hooks/useBorderDrag';
import { usePointerGestures } from '../hooks/usePointerGestures';
import { useWheelZoom } from '../hooks/useWheelZoom';

interface MapViewportProps {
    onTileClick: (tile: number) => void;
    onTileHover: (tile: number | null) => void;
    borderDrag?: BorderDragApi;
    children: ReactNode;
}

/** The clipped frame the map lives in. Handles wheel zoom, drag/pinch, border selection and tile
 *  hover/click. */
export function MapViewport({ onTileClick, onTileHover, borderDrag, children }: MapViewportProps) {
    const { frameRef, zoomAt } = useViewport();
    useWheelZoom(frameRef, zoomAt);
    const { dragging, handlers } = usePointerGestures({ onTileClick, onTileHover, borderDrag });

    return (
        <div className={`game-map-frame ${dragging ? 'dragging' : ''}`} ref={frameRef} {...handlers}>
            {children}
        </div>
    );
}

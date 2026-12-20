import type { ReactNode } from 'react';
import { useViewport } from '../context';
import type { BorderDragApi } from '../hooks/useBorderDrag';
import { usePointerGestures } from '../hooks/usePointerGestures';
import { useWheelZoom } from '../hooks/useWheelZoom';

interface MapViewportProps {
    onTileClick: (tile: number) => void;
    onTileHover: (tile: number | null) => void;
    /** Right-click on a tile, with the pointer position (for a menu at the cursor). */
    onTileRightClick?: (tile: number, clientX: number, clientY: number) => void;
    borderDrag?: BorderDragApi;
    children: ReactNode;
}

/** The clipped frame the map lives in. Handles wheel zoom, drag/pinch, border selection and tile
 *  hover/click, and turns off the browser's own mouse behaviour on the map. */
export function MapViewport({ onTileClick, onTileHover, onTileRightClick, borderDrag, children }: MapViewportProps) {
    const { frameRef, zoomAt, tileAtClient } = useViewport();
    useWheelZoom(frameRef, zoomAt);
    const { dragging, handlers } = usePointerGestures({ onTileClick, onTileHover, borderDrag });

    return (
        <div className={`game-map-frame ${dragging ? 'dragging' : ''}`} ref={frameRef} {...handlers}
            // The map is a game surface, not a web page: no browser context menu (Inspect, Save
            // image…), no dragging canvases out as images, no middle-click autoscroll.
            onContextMenu={e => {
                e.preventDefault();
                const tile = tileAtClient(e.clientX, e.clientY);
                if (tile !== null) onTileRightClick?.(tile, e.clientX, e.clientY);
            }}
            onDragStart={e => e.preventDefault()}
            onMouseDown={e => { if (e.button === 1) e.preventDefault(); }}>
            {children}
        </div>
    );
}

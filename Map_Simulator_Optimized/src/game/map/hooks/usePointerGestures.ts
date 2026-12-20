import { useRef, useState } from 'react';
import { DRAG_THRESHOLD_PX } from '../constants';
import { useViewport } from '../context';

interface GestureOptions {
    onTileClick: (tile: number) => void;
    onTileHover: (tile: number | null) => void;
}

/**
 * Pointer input on the map frame: hover, click (a press that barely moves), drag to pan and
 * two-finger pinch to zoom. Returns the handlers to spread on the frame and whether a drag is on.
 */
export function usePointerGestures({ onTileClick, onTileHover }: GestureOptions) {
    const { zoomAt, panBy, tileAtClient } = useViewport();
    const [dragging, setDragging] = useState(false);
    const lastHover = useRef<number | null>(null);
    // Active pointers (for drag and two-finger pinch) and the gesture state.
    const pointers = useRef(new Map<number, { x: number; y: number }>());
    const gesture = useRef({ startX: 0, startY: 0, moved: false, pinchDist: null as number | null });

    const hover = (tile: number | null) => {
        if (tile !== lastHover.current) {
            lastHover.current = tile;
            onTileHover(tile);
        }
    };

    const onPointerDown = (e: React.PointerEvent<HTMLElement>) => {
        if (e.button !== 0 && e.pointerType === 'mouse') return;
        e.currentTarget.setPointerCapture(e.pointerId);
        pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
        if (pointers.current.size === 1) {
            gesture.current = { startX: e.clientX, startY: e.clientY, moved: false, pinchDist: null };
        } else if (pointers.current.size === 2) {
            const [a, b] = [...pointers.current.values()];
            gesture.current.pinchDist = Math.hypot(a.x - b.x, a.y - b.y);
            gesture.current.moved = true; // a pinch is never a click
        }
    };

    const onPointerMove = (e: React.PointerEvent<HTMLElement>) => {
        const previous = pointers.current.get(e.pointerId);
        if (!previous) {
            hover(tileAtClient(e.clientX, e.clientY));
            return;
        }
        pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
        const g = gesture.current;

        if (pointers.current.size >= 2 && g.pinchDist) {
            const [a, b] = [...pointers.current.values()];
            const dist = Math.hypot(a.x - b.x, a.y - b.y);
            const rect = e.currentTarget.getBoundingClientRect();
            zoomAt(dist / g.pinchDist, (a.x + b.x) / 2 - rect.left, (a.y + b.y) / 2 - rect.top);
            g.pinchDist = dist;
            return;
        }
        if (!g.moved && Math.hypot(e.clientX - g.startX, e.clientY - g.startY) > DRAG_THRESHOLD_PX) {
            g.moved = true;
            setDragging(true);
        }
        if (g.moved) panBy(e.clientX - previous.x, e.clientY - previous.y);
    };

    const onPointerUp = (e: React.PointerEvent<HTMLElement>) => {
        if (!pointers.current.has(e.pointerId)) return;
        pointers.current.delete(e.pointerId);
        if (pointers.current.size === 0) {
            if (!gesture.current.moved) {
                const tile = tileAtClient(e.clientX, e.clientY);
                if (tile !== null) onTileClick(tile);
            }
            setDragging(false);
        } else if (pointers.current.size === 1) {
            gesture.current.pinchDist = null; // back to panning with the remaining finger
        }
    };

    const onPointerLeave = () => {
        if (pointers.current.size === 0) hover(null);
    };

    return {
        dragging,
        handlers: { onPointerDown, onPointerMove, onPointerUp, onPointerCancel: onPointerUp, onPointerLeave },
    };
}

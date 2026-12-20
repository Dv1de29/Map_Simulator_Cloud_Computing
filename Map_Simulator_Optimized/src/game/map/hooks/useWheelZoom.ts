import { useEffect, type RefObject } from 'react';
import { PINCH_ZOOM_SPEED, WHEEL_ZOOM_SPEED } from '../constants';

/**
 * Mouse wheel / trackpad pinch zoom toward the cursor. Registered natively because React's wheel
 * listener is passive and can't stop the page from scrolling; only the map captures the wheel.
 */
export function useWheelZoom(
    frameRef: RefObject<HTMLElement | null>,
    zoomAt: (factor: number, px: number, py: number) => void,
) {
    useEffect(() => {
        const el = frameRef.current;
        if (!el) return;
        const onWheel = (e: WheelEvent) => {
            e.preventDefault();
            const rect = el.getBoundingClientRect();
            const speed = e.ctrlKey ? PINCH_ZOOM_SPEED : WHEEL_ZOOM_SPEED;
            const delta = e.deltaMode === 1 ? e.deltaY * 16 : e.deltaY; // lines → pixels
            zoomAt(Math.exp(-delta * speed), e.clientX - rect.left, e.clientY - rect.top);
        };
        el.addEventListener('wheel', onWheel, { passive: false });
        return () => el.removeEventListener('wheel', onWheel);
    }, [frameRef, zoomAt]);
}

import { useLayoutEffect, useState, type RefObject } from 'react';
import { fitSize, type Size } from '../viewport';

/**
 * Measures the frame element and fits a map of mapWidth × mapHeight tiles inside it at its exact
 * aspect ratio. Re-measures whenever the frame resizes and calls `onFit` so the caller can adjust
 * the view.
 */
export function useFrameFit(
    frameRef: RefObject<HTMLElement | null>,
    mapWidth: number,
    mapHeight: number,
    onFit: (frame: Size, fitted: Size) => void,
) {
    const [layout, setLayout] = useState<{ frame: Size; fitted: Size } | null>(null);

    useLayoutEffect(() => {
        const el = frameRef.current;
        if (!el) return;
        const measure = () => {
            const { width, height } = el.getBoundingClientRect();
            if (width <= 0 || height <= 0) return;
            const frame = { width, height };
            const fitted = fitSize({ width: mapWidth, height: mapHeight }, frame);
            setLayout({ frame, fitted });
            onFit(frame, fitted);
        };
        measure();
        const observer = new ResizeObserver(measure);
        observer.observe(el);
        return () => observer.disconnect();
    }, [frameRef, mapWidth, mapHeight, onFit]);

    return { frame: layout?.frame ?? null, fitted: layout?.fitted ?? null };
}

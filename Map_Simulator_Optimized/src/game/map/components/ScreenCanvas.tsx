import { useEffect, useRef } from 'react';
import { useViewport } from '../context';
import type { Projection, Size } from '../viewport';

export type ScreenDraw = (ctx: CanvasRenderingContext2D, projection: Projection, frame: Size) => void;

/**
 * A canvas covering the frame at screen resolution (device-pixel sharp), redrawn whenever the view
 * or `draw` changes. Overlays pass a memoised `draw` that works in CSS pixels; this component sizes,
 * clears and scales the canvas.
 */
export function ScreenCanvas({ draw }: { draw: ScreenDraw }) {
    const ref = useRef<HTMLCanvasElement>(null);
    const { frame, projection } = useViewport();

    useEffect(() => {
        const canvas = ref.current;
        const ctx = canvas?.getContext('2d');
        if (!canvas || !ctx || !frame || !projection) return;
        const dpr = window.devicePixelRatio || 1;
        const cw = Math.round(frame.width * dpr), ch = Math.round(frame.height * dpr);
        if (canvas.width !== cw || canvas.height !== ch) {
            canvas.width = cw;
            canvas.height = ch;
        }
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect(0, 0, frame.width, frame.height);
        draw(ctx, projection, frame);
    }, [draw, frame, projection]);

    return <canvas ref={ref} className="map-screen-layer" />;
}

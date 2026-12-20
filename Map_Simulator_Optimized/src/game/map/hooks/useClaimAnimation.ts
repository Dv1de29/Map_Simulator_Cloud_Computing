import { useEffect, useRef, type RefObject } from 'react';
import type { EmpireInfo } from '../../types';
import { ANIMATION_MS } from '../constants';

interface ClaimAnimationOptions {
    /** Flattened [seat, tile, ...] claims of the last turn; animated once when it changes. */
    animation: Uint32Array | null;
    /** When false (e.g. the control layer is shown) the animation is skipped. */
    enabled: boolean;
    empires: EmpireInfo[];
    width: number;
    height: number;
    onDone: () => void;
}

/** Paints the last turn's claims onto a map-space canvas in claim order, then calls onDone. */
export function useClaimAnimation(canvasRef: RefObject<HTMLCanvasElement | null>, options: ClaimAnimationOptions) {
    // Only a new `animation` restarts it; the rest is read at start time.
    const latest = useRef(options);
    useEffect(() => {
        latest.current = options;
    });

    const { animation } = options;
    useEffect(() => {
        if (!animation) return;
        const { enabled, empires, width, height, onDone } = latest.current;
        const ctx = canvasRef.current?.getContext('2d', { willReadFrequently: true });
        if (!ctx || !enabled || animation.length === 0) {
            onDone();
            return;
        }
        const colors = new Map(empires.map(e => [e.seat, e.color]));
        const image = ctx.getImageData(0, 0, width, height);
        const pixels = new Uint32Array(image.data.buffer);
        const total = animation.length / 2;
        const start = performance.now();
        let painted = 0;
        let raf = 0;

        const step = (now: number) => {
            const target = Math.min(total, Math.ceil(((now - start) / ANIMATION_MS) * total));
            for (; painted < target; painted++) {
                pixels[animation[painted * 2 + 1]] = colors.get(animation[painted * 2]) ?? 0xffffffff;
            }
            ctx.putImageData(image, 0, 0);
            if (painted < total) {
                raf = requestAnimationFrame(step);
            } else {
                latest.current.onDone();
            }
        };
        raf = requestAnimationFrame(step);
        return () => cancelAnimationFrame(raf);
    }, [animation, canvasRef]);
}

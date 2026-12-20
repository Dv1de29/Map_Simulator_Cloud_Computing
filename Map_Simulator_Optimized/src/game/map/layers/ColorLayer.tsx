import { useEffect, useRef } from 'react';
import type { EmpireInfo } from '../../types';
import { MAP_CANVAS_STYLE } from '../components/mapCanvasStyle';
import { COLOR_LAYER_OPACITY } from '../constants';
import { useMapData } from '../context';
import { blitWasmImage } from '../draw/wasmImage';
import { useClaimAnimation } from '../hooks/useClaimAnimation';
import type { MapLayerMode } from '../types';

interface ColorLayerProps {
    layer: MapLayerMode;
    /** Empire whose relations the diplomacy layer shows. */
    diplomacySeat: number;
    empires: EmpireInfo[];
    animation: Uint32Array | null;
    onAnimationDone: () => void;
}

/**
 * Territory or control colours over the terrain, one pixel per tile. While a claim animation runs
 * the canvas still shows the previous turn and the animation paints the new claims; the final
 * redraw happens once it's done.
 */
export function ColorLayer({ layer, diplomacySeat, empires, animation, onAnimationDone }: ColorLayerProps) {
    const { game, memory, width, height, revision } = useMapData();
    const ref = useRef<HTMLCanvasElement>(null);

    useEffect(() => {
        if (animation) return;
        const ctx = ref.current?.getContext('2d', { willReadFrequently: true });
        if (!ctx) return;
        if (layer === 'control') {
            game.render_control();
            blitWasmImage(ctx, memory, game.control_ptr(), width, height);
        } else if (layer === 'diplomacy') {
            game.render_diplomacy(diplomacySeat);
            blitWasmImage(ctx, memory, game.diplomacy_ptr(), width, height);
        } else {
            game.render_ownership();
            blitWasmImage(ctx, memory, game.ownership_ptr(), width, height);
        }
    }, [game, memory, width, height, revision, animation, layer, diplomacySeat]);

    // Claims are animated in empire colours, so only on the territory layer.
    useClaimAnimation(ref, {
        animation, enabled: layer === 'territory', empires, width, height, onDone: onAnimationDone,
    });

    return (
        <canvas ref={ref} width={width} height={height}
            style={{ ...MAP_CANVAS_STYLE, opacity: COLOR_LAYER_OPACITY }} />
    );
}

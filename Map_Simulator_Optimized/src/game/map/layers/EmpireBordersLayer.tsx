import { useEffect, useRef } from 'react';
import { MAP_CANVAS_STYLE } from '../components/mapCanvasStyle';
import { useMapData } from '../context';

/** 0xAABBGGRR: opaque black. */
const EMPIRE_BORDER = 0xff000000;

/** Every empire's border in black, always shown. Hidden while the end-of-turn claim animation
 *  plays (the borders would already show the final territory). One pixel per tile. */
export function EmpireBordersLayer({ hidden }: { hidden: boolean }) {
    const { game, width, height, revision } = useMapData();
    const ref = useRef<HTMLCanvasElement>(null);

    useEffect(() => {
        const ctx = ref.current?.getContext('2d');
        if (!ctx) return;
        const image = ctx.createImageData(width, height);
        if (!hidden) {
            const pixels = new Uint32Array(image.data.buffer);
            for (const tile of game.all_border_tiles()) pixels[tile] = EMPIRE_BORDER;
        }
        ctx.putImageData(image, 0, 0);
    }, [game, width, height, revision, hidden]);

    return <canvas ref={ref} width={width} height={height} style={MAP_CANVAS_STYLE} />;
}

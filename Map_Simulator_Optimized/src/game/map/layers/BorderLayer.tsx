import { useEffect, useRef } from 'react';
import type { BorderPart } from '../borderParts';
import { stancePixel } from '../borderParts';
import { MAP_CANVAS_STYLE } from '../components/mapCanvasStyle';
import { useMapData } from '../context';
import type { BorderDragPreview } from '../hooks/useBorderDrag';

interface BorderLayerProps {
    /** The player's whole border, faintly shown while the border tool is active (else empty). */
    border: Uint32Array;
    parts: BorderPart[];
    selectedId: number | null;
    drag: BorderDragPreview | null;
}

const BORDER_HINT = 0xff000000; // black (pixels are 0xAABBGGRR)
const DRAG = 0xffffffff;        // white

/** Border parts in their stance colour (the selected one brighter), the part being dragged, and
 *  the player's border while selecting. One pixel per tile. */
export function BorderLayer({ border, parts, selectedId, drag }: BorderLayerProps) {
    const { width, height } = useMapData();
    const ref = useRef<HTMLCanvasElement>(null);

    useEffect(() => {
        const ctx = ref.current?.getContext('2d');
        if (!ctx) return;
        const image = ctx.createImageData(width, height);
        const pixels = new Uint32Array(image.data.buffer);
        for (const tile of border) pixels[tile] = BORDER_HINT;
        for (const part of parts) {
            const color = stancePixel(part.stance, part.id === selectedId ? 255 : 170);
            for (const tile of part.tiles) pixels[tile] = color;
        }
        if (drag) for (const tile of drag.tiles) pixels[tile] = DRAG;
        ctx.putImageData(image, 0, 0);
    }, [border, parts, selectedId, drag, width, height]);

    return <canvas ref={ref} width={width} height={height} style={MAP_CANVAS_STYLE} />;
}

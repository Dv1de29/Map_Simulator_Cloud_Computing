import { useEffect, useRef } from 'react';
import { MAP_CANVAS_STYLE } from '../components/mapCanvasStyle';
import { PREVIEW_FILL } from '../constants';
import { useMapData } from '../context';

/** Canvas pixels per tile for the preview, so it stays crisp on small maps. */
function previewScale(mapWidth: number) {
    return Math.max(1, Math.min(8, Math.ceil(2000 / mapWidth)));
}

/** Highlights the tiles the queued orders would claim. */
export function PreviewLayer({ tiles }: { tiles: Uint32Array }) {
    const { width, height } = useMapData();
    const scale = previewScale(width);
    const ref = useRef<HTMLCanvasElement>(null);

    useEffect(() => {
        const canvas = ref.current;
        const ctx = canvas?.getContext('2d');
        if (!canvas || !ctx) return;
        ctx.clearRect(0, 0, canvas.width, canvas.height);
        ctx.fillStyle = PREVIEW_FILL;
        for (const tile of tiles) {
            ctx.fillRect((tile % width) * scale, Math.floor(tile / width) * scale, scale, scale);
        }
    }, [tiles, width, scale]);

    return <canvas ref={ref} width={width * scale} height={height * scale} style={MAP_CANVAS_STYLE} />;
}

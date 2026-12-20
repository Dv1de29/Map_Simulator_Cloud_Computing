import { useEffect, useRef } from 'react';
import { MAP_CANVAS_STYLE } from '../components/mapCanvasStyle';
import { useMapData } from '../context';
import { blitWasmImage } from '../draw/wasmImage';

/** Terrain colours, one pixel per tile. Drawn once: terrain never changes during a game. */
export function TerrainLayer() {
    const { game, memory, width, height } = useMapData();
    const ref = useRef<HTMLCanvasElement>(null);

    useEffect(() => {
        const ctx = ref.current?.getContext('2d');
        if (!ctx) return;
        game.render_terrain();
        blitWasmImage(ctx, memory, game.terrain_ptr(), width, height);
    }, [game, memory, width, height]);

    return <canvas ref={ref} width={width} height={height} style={MAP_CANVAS_STYLE} />;
}

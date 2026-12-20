import { useCallback } from 'react';
import { ScreenCanvas, type ScreenDraw } from '../components/ScreenCanvas';
import type { BorderDragPreview } from '../hooks/useBorderDrag';

/** While dragging a border part: a line from where the drag started to the pointer, with dots at
 *  both ends (red when the engine found no border path between them). */
export function BorderDragOverlay({ drag }: { drag: BorderDragPreview }) {
    const { start, current } = drag;
    const valid = drag.tiles.length > 0;
    const draw = useCallback<ScreenDraw>((ctx, p) => {
        const [x0, y0] = p.tileCentre(start);
        const [x1, y1] = p.tileCentre(current);
        ctx.setLineDash([6, 4]);
        ctx.lineWidth = 2;
        ctx.strokeStyle = valid ? 'rgba(255, 255, 255, 0.9)' : 'rgba(255, 80, 80, 0.9)';
        ctx.beginPath();
        ctx.moveTo(x0, y0);
        ctx.lineTo(x1, y1);
        ctx.stroke();
        ctx.setLineDash([]);
        for (const [x, y] of [[x0, y0], [x1, y1]]) {
            ctx.beginPath();
            ctx.arc(x, y, 5, 0, Math.PI * 2);
            ctx.fillStyle = valid ? '#fff' : '#ff5050';
            ctx.fill();
            ctx.strokeStyle = '#000';
            ctx.lineWidth = 1.5;
            ctx.stroke();
        }
    }, [start, current, valid]);
    return <ScreenCanvas draw={draw} />;
}

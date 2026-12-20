import { useCallback } from 'react';
import { ScreenCanvas, type ScreenDraw } from '../components/ScreenCanvas';
import { drawControlGrid } from '../draw/controlGrid';
import { useControlGridMedians } from '../hooks/useControlGridMedians';

/** Grid of median control per cell; the cells get finer as you zoom in. */
export function ControlGridOverlay() {
    const medians = useControlGridMedians();
    const draw = useCallback<ScreenDraw>((ctx, p, frame) => drawControlGrid(ctx, p, frame, cell => medians.get(cell)), [medians]);
    return <ScreenCanvas draw={draw} />;
}

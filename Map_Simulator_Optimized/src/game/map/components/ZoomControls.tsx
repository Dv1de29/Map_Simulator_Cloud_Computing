import { BUTTON_ZOOM_STEP } from '../constants';
import { useViewport } from '../context';

/** Zoom in / out / fit buttons and the current zoom level. */
export function ZoomControls() {
    const { view, maxZoom, zoomCentre, fitView } = useViewport();
    return (
        // Stop presses here from starting a pan or placing an order on the map below.
        <div className="zoom-controls" onPointerDown={e => e.stopPropagation()}>
            <button title="Zoom in" onClick={() => zoomCentre(BUTTON_ZOOM_STEP)} disabled={view.zoom >= maxZoom}>+</button>
            <button title="Zoom out" onClick={() => zoomCentre(1 / BUTTON_ZOOM_STEP)} disabled={view.zoom <= 1}>−</button>
            <button title="Fit the whole map" onClick={fitView} disabled={view.zoom === 1}>⤢</button>
            <span>{Math.round(view.zoom * 100)}%</span>
        </div>
    );
}

import type { ReactNode } from 'react';
import { useViewport } from '../context';

/** Container for layers drawn in map space (one pixel per tile). It is moved and scaled by the
 *  zoom/pan transform, so its children never need to know about the view. */
export function MapSpace({ children }: { children: ReactNode }) {
    const { fitted, view } = useViewport();
    return (
        <div
            className="game-map"
            style={fitted ? {
                width: fitted.width,
                height: fitted.height,
                transform: `translate(${view.x}px, ${view.y}px) scale(${view.zoom})`,
            } : { visibility: 'hidden' }}
        >
            {children}
        </div>
    );
}

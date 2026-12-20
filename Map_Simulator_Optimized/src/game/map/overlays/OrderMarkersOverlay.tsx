import { useCallback } from 'react';
import type { Order } from '../../types';
import { ScreenCanvas, type ScreenDraw } from '../components/ScreenCanvas';
import { drawOrderMarker, orderTile } from '../draw/markers';

/** A marker on the target tile of every queued order. */
export function OrderMarkersOverlay({ queue }: { queue: Order[] }) {
    const draw = useCallback<ScreenDraw>((ctx, p) => {
        for (const order of queue) {
            const [x, y] = p.tileCentre(orderTile(order));
            drawOrderMarker(ctx, order, x, y);
        }
    }, [queue]);
    return <ScreenCanvas draw={draw} />;
}

/** Markers drawn on the screen layer, at a constant size whatever the zoom. */
import type { CityInfo, Order } from '../../types';
import { CAPITAL_MARKER_PX, CITY_MARKER_PX, ORDER_MARKER_PX } from '../constants';

/** The tile an order points at, or null for orders without one (borders, Expand). */
export function orderTile(order: Order): number | null {
    if ('PlaceCapital' in order) return order.PlaceCapital.tile;
    if ('BuildCity' in order) return order.BuildCity.tile;
    return null;
}

/** Capital / city orders: a circle on the tile. */
export function drawOrderMarker(ctx: CanvasRenderingContext2D, x: number, y: number) {
    ctx.lineWidth = 2;
    ctx.strokeStyle = '#ffffff';
    ctx.beginPath();
    ctx.arc(x, y, ORDER_MARKER_PX, 0, Math.PI * 2);
    ctx.stroke();
}

/** Capitals as stars, other cities as squares, filled with the owner's colour. */
export function drawCityMarker(ctx: CanvasRenderingContext2D, city: CityInfo, color: string, x: number, y: number) {
    ctx.fillStyle = color;
    ctx.strokeStyle = '#000';
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    if (city.isCapital) {
        const r = CAPITAL_MARKER_PX;
        for (let i = 0; i < 10; i++) {
            const radius = i % 2 === 0 ? r : r / 2;
            const a = -Math.PI / 2 + (i * Math.PI) / 5;
            ctx.lineTo(x + radius * Math.cos(a), y + radius * Math.sin(a));
        }
        ctx.closePath();
    } else {
        const r = CITY_MARKER_PX;
        ctx.rect(x - r, y - r, r * 2, r * 2);
    }
    ctx.fill();
    ctx.stroke();
}

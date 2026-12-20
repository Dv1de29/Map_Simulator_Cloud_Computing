// Human-readable text for orders, results and tiles.
import type { Order, OrderReport, Rejection, TileInfo } from './types';
import { get_activeInfo_resource, get_activeInfo_terrain } from '../types/types';

export const coords = (tile: number, width: number) => `(${tile % width}, ${Math.floor(tile / width)})`;

export function describeOrder(order: Order, width: number): string {
    if ('PlaceCapital' in order) return `Place capital at ${coords(order.PlaceCapital.tile, width)}`;
    if ('SetBorder' in order) return `${order.SetBorder.stance} border (${order.SetBorder.tiles.length} tiles)`;
    if ('Expand' in order) return `Expand from Attack borders, up to ${order.Expand.budget} gold`;
    return `Build city at ${coords(order.BuildCity.tile, width)}`;
}

const REJECTION_TEXT: Record<string, string> = {
    OutOfBounds: 'outside the map',
    NotLiveable: "can't be owned (water)",
    NotYourTile: 'not your territory',
    CityExists: 'there is already a city there',
    NoCapital: 'place your capital first',
    AlreadyHasCapital: 'you already have a capital',
    NotEnoughGold: 'not enough gold',
    NoArmy: 'no army to expand with',
    ZeroBudget: 'budget is zero',
    BadBorderSize: 'border part is empty or too long',
    NoAttackBorder: 'no Attack border part this turn',
    DuplicateExpand: 'only one expansion per turn',
    TooManyOrders: 'too many orders this turn',
    Eliminated: 'your empire was eliminated',
};

export function describeRejection(r: Rejection): string {
    if (typeof r === 'string') return REJECTION_TEXT[r] ?? r;
    if ('NotBorderTile' in r) return `tile ${r.NotBorderTile.tile} is not on your border`;
    return `tile owned by empire ${r.TileOwned.owner + 1}`;
}

export function describeResult(report: OrderReport): { ok: boolean; text: string } {
    const result = report.result;
    if ('Err' in result) return { ok: false, text: `Rejected: ${describeRejection(result.Err)}` };
    const effect = result.Ok;
    if ('CapitalPlaced' in effect) return { ok: true, text: 'Capital founded' };
    if ('CityBuilt' in effect) return { ok: true, text: `City built for ${effect.CityBuilt.gold_spent} gold` };
    if ('BorderSet' in effect) {
        const { stance, tiles } = effect.BorderSet;
        return { ok: true, text: stance === 'Attack' ? `${tiles} tiles to attack from` : `${stance}: no effect yet` };
    }
    const e = effect.Expanded;
    return { ok: true, text: `Claimed ${e.tiles_claimed} tiles for ${e.gold_spent} of ${e.budget} gold and ${e.army_spent} army` };
}

/** `names[seat]`, when given, names the owner instead of "empire N". */
export function describeTile(tile: TileInfo, names?: string[]): string {
    const terrain = get_activeInfo_terrain(tile.terrain).name;
    const resource = tile.resource !== '.' && tile.resourceValue > 0
        ? `, ${get_activeInfo_resource(tile.resource).name} (${tile.resourceValue})` : '';
    const owner = tile.owner === null ? 'neutral' : (names?.[tile.owner] || `empire ${tile.owner + 1}`);
    const city = tile.city !== null ? ', city' : '';
    const control = tile.owner !== null ? `, control ${tile.control}` : '';
    return `${terrain}${resource}: ${owner}${city}${control}`;
}

/** 0xAABBGGRR (pixel-buffer colour) → "#RRGGBB". */
export function colorIntToHex(c: number): string {
    const r = c & 0xff, g = (c >> 8) & 0xff, b = (c >> 16) & 0xff;
    return '#' + [r, g, b].map(v => v.toString(16).padStart(2, '0')).join('');
}

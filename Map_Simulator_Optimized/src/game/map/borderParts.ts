/** Border parts the player marks for one turn, and the colours they're drawn in. */
import type { Stance } from '../types';

export interface BorderPart {
    id: number;
    tiles: number[];
    stance: Stance;
}

export const STANCES: Stance[] = ['Attack', 'Defend', 'Hold'];

/** CSS colour per stance (sidebar buttons, legend). */
export const STANCE_COLOR: Record<Stance, string> = {
    Attack: '#ff3b30',
    Defend: '#2f80ff',
    Hold: '#ffd60a',
};

/** Pixel colour (0xAABBGGRR) per stance, for the map-space layer. */
export function stancePixel(stance: Stance, alpha: number): number {
    const hex = STANCE_COLOR[stance];
    const r = parseInt(hex.slice(1, 3), 16), g = parseInt(hex.slice(3, 5), 16), b = parseInt(hex.slice(5, 7), 16);
    return ((alpha << 24) | (b << 16) | (g << 8) | r) >>> 0;
}

/** Adds a new part, taking its tiles away from older parts (a tile belongs to one part only);
 *  parts left empty are dropped. */
export function addBorderPart(parts: BorderPart[], part: BorderPart): BorderPart[] {
    const taken = new Set(part.tiles);
    const kept = parts
        .map(p => ({ ...p, tiles: p.tiles.filter(t => !taken.has(t)) }))
        .filter(p => p.tiles.length > 0);
    return [...kept, part];
}

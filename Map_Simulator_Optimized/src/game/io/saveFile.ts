/**
 * Saved games: the engine's binary state plus what the engine doesn't store (empire names and
 * the seat you play). The same payload is used for the browser slot and for exported files.
 */
import { Game } from 'rust_simulator';

export const SAVE_FILE_EXTENSION = '.mapsim.json';
export const SAVE_FILE_FORMAT = 'mapsim-save';

export interface SavePayload {
    format?: string;
    names: string[];
    playerSeat: number;
    /** Base64 of `game.save()`. */
    data: string;
}

export function encodeSave(game: Game, names: string[], playerSeat: number): string {
    const bytes = game.save();
    let binary = '';
    for (let i = 0; i < bytes.length; i += 0x8000) {
        binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    }
    const payload: SavePayload = { format: SAVE_FILE_FORMAT, names, playerSeat, data: btoa(binary) };
    return JSON.stringify(payload);
}

/** Parses a save (also the older `{ name, data }` browser slot). Throws with a readable reason. */
export function decodeSave(text: string): { game: Game; names: string[]; playerSeat: number } {
    let raw: { format?: string; names?: string[]; name?: string; playerSeat?: number; data?: string };
    try {
        raw = JSON.parse(text);
    } catch {
        throw new Error('not a saved game (not JSON)');
    }
    if (raw.format !== undefined && raw.format !== SAVE_FILE_FORMAT) {
        throw new Error(raw.format === 'mapsim-preset' ? 'this is a preset; use Import preset on the setup screen' : 'not a saved game');
    }
    if (typeof raw.data !== 'string') throw new Error('not a saved game (no game data)');
    const bytes = Uint8Array.from(atob(raw.data), c => c.charCodeAt(0));
    const game = Game.load(bytes); // throws on corrupt data or an older save format
    const count = JSON.parse(game.empires_json()).length as number;
    const names = raw.names ?? [raw.name ?? 'My Empire'];
    const playerSeat = Math.min(Math.max(0, raw.playerSeat ?? 0), count - 1);
    return { game, names, playerSeat };
}

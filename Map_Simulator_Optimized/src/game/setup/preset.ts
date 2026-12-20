/**
 * Presets: a setup (map, empires with capitals and starting sizes, which one you play, game
 * rules) as a small, readable JSON file. Importing it fills the setup screen, so the same start
 * can be replayed or edited. It stores the *choices*, not the resulting map, so it stays valid
 * when the start rules change.
 */
import { INITIAL_SETTINGS } from '../../assets/initials';
import { fetchMap } from '../../assets/utils';
import type { SettingsValue } from '../../types/types';
import {
    DEFAULT_START_TILES, MAPS, MAX_EMPIRES, MAX_START_TILES, newDraft, type DraftEmpire, type SetupForm,
} from './drafts';

export const PRESET_FORMAT = 'mapsim-preset';
export const PRESET_VERSION = 1;
export const PRESET_FILE_EXTENSION = '.preset.json';

export interface PresetEmpire {
    name: string;
    color: string;
    startTiles: number;
    costs: SettingsValue;
    /** `[x, y]`, or null to place it in the first turn (only the empire you play). */
    capital: [number, number] | null;
}

export interface Preset {
    format: typeof PRESET_FORMAT;
    version: number;
    map: string;
    /** `[width, height]` of the map when the preset was made; checked on import. */
    mapSize: [number, number];
    rules: SetupForm['rules'];
    /** Index into `empires`. */
    playAs: number;
    empires: PresetEmpire[];
}

export function toPreset(form: SetupForm, mapWidth: number, mapHeight: number): Preset {
    return {
        format: PRESET_FORMAT,
        version: PRESET_VERSION,
        map: form.map,
        mapSize: [mapWidth, mapHeight],
        rules: { ...form.rules },
        playAs: Math.max(0, form.drafts.findIndex(d => d.id === form.playerId)),
        empires: form.drafts.map(d => ({
            name: d.name,
            color: d.color,
            startTiles: d.startTiles,
            costs: { ...d.costs },
            capital: d.capital === null ? null : [d.capital % mapWidth, Math.floor(d.capital / mapWidth)],
        })),
    };
}

/** Width and height of a map file's text. */
function mapSizeOf(text: string): [number, number] {
    const rows = text.split('\n').map(r => r.replace(/\r$/, '')).filter(r => r.length > 0);
    return [rows[0]?.length ?? 0, rows.length];
}

const isInt = (v: unknown, min: number, max: number): v is number =>
    typeof v === 'number' && Number.isInteger(v) && v >= min && v <= max;

/**
 * Reads a preset file into a setup form. Checks the format, that the map exists and still has
 * the same size, and every value's range. Throws with a readable reason. Capitals on water are
 * left to the setup screen, which reports them like any other placement.
 */
export async function fromPreset(text: string, current: SetupForm): Promise<SetupForm> {
    let raw: Partial<Preset> & { format?: string };
    try {
        raw = JSON.parse(text);
    } catch {
        throw new Error('not a preset (not JSON)');
    }
    if (raw.format !== PRESET_FORMAT) {
        throw new Error(raw.format === 'mapsim-save' ? 'this is a saved game; use Import save' : 'not a preset file');
    }
    if (!isInt(raw.version, 1, PRESET_VERSION)) {
        throw new Error(`preset version ${raw.version} is newer than this app understands`);
    }
    if (typeof raw.map !== 'string' || !MAPS.some(([value]) => value === raw.map)) {
        throw new Error(`unknown map "${raw.map}"`);
    }
    const mapText = await fetchMap(raw.map);
    if (!mapText) throw new Error(`couldn't load map "${raw.map}"`);
    const [width, height] = mapSizeOf(mapText);
    if (!Array.isArray(raw.mapSize) || raw.mapSize[0] !== width || raw.mapSize[1] !== height) {
        throw new Error(`the map "${raw.map}" has changed size since this preset was made (now ${width}×${height})`);
    }
    if (!Array.isArray(raw.empires) || raw.empires.length === 0 || raw.empires.length > MAX_EMPIRES) {
        throw new Error(`a preset needs 1–${MAX_EMPIRES} empires`);
    }

    const rules = { ...current.rules };
    if (raw.rules) {
        if (isInt(raw.rules.victoryPercent, 1, 100)) rules.victoryPercent = raw.rules.victoryPercent;
        if (isInt(raw.rules.startingTreasury, 0, 1_000_000)) rules.startingTreasury = raw.rules.startingTreasury;
        if (isInt(raw.rules.startingArmy, 0, 1_000_000)) rules.startingArmy = raw.rules.startingArmy;
    }

    const drafts: DraftEmpire[] = raw.empires.map((e, i) => {
        const draft = newDraft(current.nextId + i, i);
        if (typeof e.name === 'string') draft.name = e.name.slice(0, 60);
        if (typeof e.color === 'string' && /^#[0-9a-fA-F]{6}$/.test(e.color)) draft.color = e.color;
        draft.startTiles = isInt(e.startTiles, 1, MAX_START_TILES) ? e.startTiles : DEFAULT_START_TILES;
        draft.costs = { ...INITIAL_SETTINGS };
        for (const key of Object.keys(INITIAL_SETTINGS) as (keyof SettingsValue)[]) {
            const v = e.costs?.[key];
            if (isInt(v, 1, 100_000)) draft.costs[key] = v;
        }
        if (e.capital !== null && e.capital !== undefined) {
            const [x, y] = e.capital;
            if (!isInt(x, 0, width - 1) || !isInt(y, 0, height - 1)) {
                throw new Error(`${draft.name}: capital (${x}, ${y}) is outside the map`);
            }
            draft.capital = y * width + x;
        }
        return draft;
    });
    const playAs = isInt(raw.playAs, 0, drafts.length - 1) ? raw.playAs : 0;

    return {
        ...current,
        map: raw.map,
        drafts,
        activeId: drafts[playAs].id,
        playerId: drafts[playAs].id,
        rules,
        nextId: current.nextId + drafts.length,
    };
}

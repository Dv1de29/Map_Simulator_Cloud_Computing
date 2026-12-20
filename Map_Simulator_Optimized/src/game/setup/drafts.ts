/**
 * Empires created on the setup screen, before the game starts.
 *
 * A draft becomes one seat of the game (seat = its index in the list). If it has a capital, the
 * capital is placed with the game's first turn, so the game starts with that empire already on
 * the map (see `buildSetupGame`).
 */
import { Game } from 'rust_simulator';
import { formatSettings, hexToColorInt } from '../../assets/utils';
import { INITIAL_SETTINGS } from '../../assets/initials';
import type { SettingsValue } from '../../types/types';
import type { GameSetup, OrderReport, TurnResult } from '../types';

export interface DraftEmpire {
    id: number;
    name: string;
    /** "#RRGGBB" */
    color: string;
    costs: SettingsValue;
    /** Tiles (capital included) the empire starts with, claimed cheapest first from the capital. */
    startTiles: number;
    /** Capital tile chosen on the setup map, or null to place it later (your own empire only). */
    capital: number | null;
}

export interface GameRulesForm {
    victoryPercent: number;
    startingTreasury: number;
    startingArmy: number;
}

export interface SetupForm {
    map: string;
    drafts: DraftEmpire[];
    /** Draft being edited / placed by clicking the map. */
    activeId: number;
    /** Draft you play as. */
    playerId: number;
    rules: GameRulesForm;
    seed: number;
    nextId: number;
}

export function initialSetupForm(): SetupForm {
    return {
        map: 'europe',
        drafts: [newDraft(1, 0)],
        activeId: 1,
        playerId: 1,
        rules: { victoryPercent: 40, startingTreasury: 100, startingArmy: 50 },
        seed: Math.floor(Math.random() * 2 ** 31),
        nextId: 2,
    };
}

export const MAPS: [string, string][] = [
    ['europe', 'Europe'], ['world', 'World'], ['africa', 'Africa'], ['east_asia', 'East Asia'],
    ['middle_east', 'Middle East'], ['south_america', 'South America'],
    ['west_mediteranean', 'West Mediterranean'], ['scandinavia', 'Scandinavia'],
];

/** Most empires in one game: the engine stores each tile's owner in one byte. */
export const MAX_EMPIRES = 255;

/** Starting area of a new empire, in tiles. */
export const DEFAULT_START_TILES = 200;
export const MAX_START_TILES = 5000;

/** Colours given to new empires, in order. */
const PALETTE = ['#E0442B', '#2B7BE0', '#2BB24C', '#E0B82B', '#9B2BE0', '#2BD0E0', '#E02B9B', '#8A5A2B'];

/** The palette first, then hues spread by the golden angle so every empire looks different. */
function draftColor(index: number): string {
    if (index < PALETTE.length) return PALETTE[index];
    const hue = (index * 137.508) % 360;
    const lightness = 45 + (index % 3) * 8;
    const f = (n: number) => {
        const k = (n + hue / 30) % 12;
        const a = 0.7 * Math.min(lightness / 100, 1 - lightness / 100);
        const c = lightness / 100 - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
        return Math.round(c * 255).toString(16).padStart(2, '0');
    };
    return `#${f(0)}${f(8)}${f(4)}`;
}

export function newDraft(id: number, index: number): DraftEmpire {
    return {
        id,
        name: index === 0 ? 'My Empire' : `Empire ${index + 1}`,
        color: draftColor(index),
        costs: { ...INITIAL_SETTINGS },
        startTiles: DEFAULT_START_TILES,
        capital: null,
    };
}

/**
 * Creates the game for these drafts. Every draft with a capital has it placed in turn 0, so the
 * returned game shows those empires with their starting areas. Without any capital the game is
 * left at turn 0. Returns the game and any capital that was rejected (seat → report).
 */
export function buildSetupGame(
    mapText: string,
    drafts: DraftEmpire[],
    rules: GameRulesForm,
    seed: number,
): { game: Game; rejected: OrderReport[] } {
    const setup: GameSetup = {
        players: drafts.map(d => ({
            color: hexToColorInt(d.color) >>> 0,
            costs: Array.from(formatSettings(d.costs)),
            startTiles: d.startTiles,
        })),
        victoryPercent: rules.victoryPercent,
        startingTreasury: rules.startingTreasury,
        startingArmy: rules.startingArmy,
        seed,
    };
    const game = Game.new(mapText, undefined, JSON.stringify(setup));
    const orders = drafts
        .map((d, seat) => [seat, d.capital === null ? [] : [{ PlaceCapital: { tile: d.capital } }]] as const)
        .filter(([, list]) => list.length > 0);
    if (orders.length === 0) return { game, rejected: [] };
    try {
        const result = JSON.parse(game.play_turn(JSON.stringify(orders))) as TurnResult;
        return { game, rejected: result.reports.filter(r => 'Err' in r.result) };
    } catch (e) {
        game.free();
        throw e;
    }
}

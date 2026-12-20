import { useEffect, useRef, useState } from 'react';
import type { Game } from 'rust_simulator';
import { fetchMap } from '../../assets/utils';
import type { OrderReport } from '../types';
import { buildSetupGame, type DraftEmpire, type GameRulesForm } from './drafts';

/** Wait this long after the last change before rebuilding the preview (sliders fire often). */
const REBUILD_DELAY_MS = 120;

export interface SetupPreview {
    game: Game | null;
    /** Bumped on every rebuild, for the map layers. */
    revision: number;
    /** Capitals the engine refused (e.g. two empires on the same tile). */
    rejected: OrderReport[];
    mapText: string | null;
    error: string | null;
}

/**
 * The setup screen's map: a real game built from the drafts (capitals placed, starting areas
 * claimed), rebuilt whenever the map, the empires or the rules change. What you see is what the
 * game will start with.
 */
export function useSetupPreview(map: string, drafts: DraftEmpire[], rules: GameRulesForm, seed: number): SetupPreview {
    const [mapText, setMapText] = useState<{ map: string; text: string } | null>(null);
    const [preview, setPreview] = useState<{ game: Game | null; revision: number; rejected: OrderReport[] }>(
        { game: null, revision: 0, rejected: [] });
    const [error, setError] = useState<string | null>(null);
    const cache = useRef(new Map<string, string>());

    // Load the map text once per map.
    useEffect(() => {
        let cancelled = false;
        const cached = cache.current.get(map);
        if (cached) {
            setMapText({ map, text: cached });
            return;
        }
        fetchMap(map).then(text => {
            if (cancelled) return;
            if (!text) return setError(`Couldn't load map "${map}"`);
            cache.current.set(map, text);
            setMapText({ map, text });
        });
        return () => { cancelled = true; };
    }, [map]);

    // Rebuild the preview game after changes settle.
    const text = mapText?.map === map ? mapText.text : null;
    useEffect(() => {
        if (!text) return;
        const timer = window.setTimeout(() => {
            try {
                const { game, rejected } = buildSetupGame(text, drafts, rules, seed);
                setPreview(p => ({ game, revision: p.revision + 1, rejected }));
                setError(null);
            } catch (e) {
                setError(String(e));
            }
        }, REBUILD_DELAY_MS);
        return () => window.clearTimeout(timer);
    }, [text, drafts, rules, seed]);

    // Free each preview game once the next one is on screen.
    const game = preview.game;
    useEffect(() => () => game?.free(), [game]);

    return { game: text ? game : null, revision: preview.revision, rejected: preview.rejected, mapText: text, error };
}

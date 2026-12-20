import { useCallback, useMemo, useRef, useState } from 'react';
import type { Game } from 'rust_simulator';

/** Live state of a border drag, for drawing it. */
export interface BorderDragPreview {
    start: number;
    current: number;
    /** The border part the engine would create from start to current (empty if invalid). */
    tiles: Uint32Array;
}

/** What the pointer handlers call while a border drag runs. */
export interface BorderDragApi {
    enabled: boolean;
    /** Start a drag at `tile`; false if the tile isn't near the player's border (then it pans). */
    begin(tile: number): boolean;
    move(tile: number | null): void;
    /** Finish the drag; creates the part if it's valid. */
    end(): void;
    cancel(): void;
}

/**
 * Selecting a part of the border by dragging from one border point to another. The selection
 * lives here (React) while dragging; the engine only answers "which border tiles lie between
 * these two points" (`border_segment`). On release the part is handed to `onDrawn`.
 */
export function useBorderDrag(game: Game, seat: number, enabled: boolean, onDrawn: (tiles: number[]) => void) {
    const [preview, setPreview] = useState<BorderDragPreview | null>(null);
    const previewRef = useRef<BorderDragPreview | null>(null);

    const update = useCallback((next: BorderDragPreview | null) => {
        previewRef.current = next;
        setPreview(next);
    }, []);

    const api = useMemo<BorderDragApi>(() => ({
        enabled,
        begin(tile) {
            if (game.border_segment(seat, tile, tile).length === 0) return false;
            update({ start: tile, current: tile, tiles: game.border_segment(seat, tile, tile) });
            return true;
        },
        move(tile) {
            const p = previewRef.current;
            if (!p || tile === null || tile === p.current) return;
            update({ start: p.start, current: tile, tiles: game.border_segment(seat, p.start, tile) });
        },
        end() {
            const p = previewRef.current;
            update(null);
            if (p && p.tiles.length > 0) onDrawn(Array.from(p.tiles));
        },
        cancel() {
            update(null);
        },
    }), [enabled, game, seat, onDrawn, update]);

    return { api, preview };
}

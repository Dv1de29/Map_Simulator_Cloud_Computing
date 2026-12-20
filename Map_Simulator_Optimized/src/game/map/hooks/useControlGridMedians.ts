import { useMemo } from 'react';
import type { Game } from 'rust_simulator';
import { useMapData } from '../context';

/** Median control per grid cell from the engine, computed once per cell size. */
export class ControlGridMedians {
    private readonly game: Game;
    private readonly byCell = new Map<number, Uint8Array>();

    constructor(game: Game) {
        this.game = game;
    }

    get(cell: number): Uint8Array {
        let grid = this.byCell.get(cell);
        if (!grid) {
            grid = this.game.control_grid(cell);
            this.byCell.set(cell, grid);
        }
        return grid;
    }
}

/** A medians cache for the current game state; replaced whenever the game changes (new revision). */
export function useControlGridMedians(): ControlGridMedians {
    const { game, revision } = useMapData();
    // `revision` is a dependency on purpose: a new revision means new medians.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    return useMemo(() => new ControlGridMedians(game), [game, revision]);
}

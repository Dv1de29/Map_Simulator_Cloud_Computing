/**
 * Random capital spots for "Add random empires": land tiles, spread out so no two capitals
 * (new or existing) are close to each other.
 */

/** Map letters of land a capital may stand on (everything but water and unknown). */
const LAND = new Set(['R', 'P', 'M', 'D', 'F', 'I']);
/** Random tiles tried per capital before relaxing the spacing. */
const TRIES = 400;
/** Spacing never drops below this many tiles. */
const MIN_SPACING = 3;

export interface MapGrid {
    width: number;
    height: number;
    /** Indices of land tiles. */
    land: number[];
}

export function parseGrid(mapText: string): MapGrid {
    const rows = mapText.split('\n').map(r => r.replace(/\r$/, '')).filter(r => r.length > 0);
    const width = rows[0]?.length ?? 0;
    const land: number[] = [];
    rows.forEach((row, y) => {
        for (let x = 0; x < row.length; x++) if (LAND.has(row[x])) land.push(y * width + x);
    });
    return { width, height: rows.length, land };
}

/**
 * Up to `count` new capital tiles, each at least a spacing away from every other capital. The
 * spacing starts from how much land each empire would get if spread evenly and shrinks only
 * when no spot is left. May return fewer than `count` on a crowded map.
 */
export function randomCapitals(grid: MapGrid, existing: number[], count: number): number[] {
    const { width, land } = grid;
    if (land.length === 0) return [];
    const taken = [...existing];
    const placed: number[] = [];
    let spacing = Math.max(MIN_SPACING * 2, Math.floor(Math.sqrt(land.length / (existing.length + count)) * 0.7));
    const farEnough = (tile: number) => {
        const x = tile % width, y = Math.floor(tile / width);
        return taken.every(t => {
            const dx = (t % width) - x, dy = Math.floor(t / width) - y;
            return dx * dx + dy * dy >= spacing * spacing;
        });
    };
    while (placed.length < count) {
        let found: number | null = null;
        for (let i = 0; i < TRIES && found === null; i++) {
            const tile = land[Math.floor(Math.random() * land.length)];
            if (farEnough(tile)) found = tile;
        }
        if (found !== null) {
            taken.push(found);
            placed.push(found);
        } else if (spacing > MIN_SPACING) {
            spacing = Math.max(MIN_SPACING, Math.floor(spacing * 0.8));
        } else {
            break; // no room left
        }
    }
    return placed;
}

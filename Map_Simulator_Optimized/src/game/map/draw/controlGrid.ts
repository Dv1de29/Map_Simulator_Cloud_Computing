/** The control grid: cell lines plus each cell's median control, drawn at screen resolution. */
import { EMPTY_CELL, GRID_CELL_TILES, MIN_GRID_CELL_PX } from '../constants';
import type { Projection, Size } from '../viewport';

/** Grid cell size in tiles: the smallest allowed size at least MIN_GRID_CELL_PX on screen. */
export function gridCellTiles(tilePx: number): number {
    return GRID_CELL_TILES.find(n => n * tilePx >= MIN_GRID_CELL_PX) ?? GRID_CELL_TILES[GRID_CELL_TILES.length - 1];
}

export function drawControlGrid(
    ctx: CanvasRenderingContext2D,
    p: Projection,
    frame: Size,
    medians: (cell: number) => Uint8Array,
) {
    const { view, mapWidth: width, mapHeight: height } = p;
    const cell = gridCellTiles(p.tilePx);
    const cellPx = cell * p.tilePx;
    const cols = Math.ceil(width / cell), rows = Math.ceil(height / cell);
    const grid = medians(cell);
    // Only the cells that are on screen.
    const c0 = Math.max(0, Math.floor(-view.x / cellPx)), c1 = Math.min(cols, Math.ceil((frame.width - view.x) / cellPx));
    const r0 = Math.max(0, Math.floor(-view.y / cellPx)), r1 = Math.min(rows, Math.ceil((frame.height - view.y) / cellPx));

    // Cell lines.
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.22)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let c = Math.max(1, c0); c < c1; c++) {
        const x = Math.round(p.toScreen(c * cell, 0)[0]) + 0.5;
        ctx.moveTo(x, Math.max(0, view.y)); ctx.lineTo(x, Math.min(frame.height, p.mapBottom));
    }
    for (let r = Math.max(1, r0); r < r1; r++) {
        const y = Math.round(p.toScreen(0, r * cell)[1]) + 0.5;
        ctx.moveTo(Math.max(0, view.x), y); ctx.lineTo(Math.min(frame.width, p.mapRight), y);
    }
    ctx.stroke();

    // Median per cell.
    const fontPx = Math.max(9, Math.min(16, cellPx * 0.42));
    ctx.font = `600 ${fontPx}px sans-serif`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.lineJoin = 'round';
    for (let r = r0; r < r1; r++) {
        for (let c = c0; c < c1; c++) {
            const value = grid[r * cols + c];
            if (value === EMPTY_CELL) continue;
            // Centre of the part of the cell that lies on the map (edge cells can be partial).
            const [x0, y0] = p.toScreen(c * cell, r * cell);
            const [x1, y1] = p.toScreen(Math.min((c + 1) * cell, width), Math.min((r + 1) * cell, height));
            const x = (x0 + x1) / 2, y = (y0 + y1) / 2;
            ctx.strokeStyle = 'rgba(0, 0, 0, 0.85)';
            ctx.lineWidth = 3;
            ctx.strokeText(String(value), x, y);
            ctx.fillStyle = '#fff';
            ctx.fillText(String(value), x, y);
        }
    }

    // Caption.
    const label = `grid cell: ${cell}×${cell} tiles · median control of owned tiles`;
    ctx.font = '600 12px sans-serif';
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';
    ctx.fillStyle = 'rgba(0, 0, 0, 0.6)';
    ctx.fillRect(6, 6, ctx.measureText(label).width + 12, 20);
    ctx.fillStyle = '#fff';
    ctx.fillText(label, 12, 10);
}

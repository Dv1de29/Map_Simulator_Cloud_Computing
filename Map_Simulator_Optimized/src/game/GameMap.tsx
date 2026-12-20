import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { Game } from 'rust_simulator';
import type { CityInfo, EmpireInfo, Order } from './types';
import { colorIntToHex } from './describe';

export type MapLayerMode = 'territory' | 'control';

interface GameMapProps {
    game: Game;
    /** What the colour layer shows: empire colours, or zone of control (red low → green full). */
    layer: MapLayerMode;
    memory: WebAssembly.Memory;
    /** Bumped whenever the game state changed and layers must be redrawn. */
    revision: number;
    empires: EmpireInfo[];
    cities: CityInfo[];
    queue: Order[];
    previewTiles: Uint32Array;
    /** Flattened [seat, tile, ...] claims of the last turn, animated once when it changes. */
    animation: Uint32Array | null;
    onAnimationDone: () => void;
    onTileClick: (tile: number) => void;
    onTileHover: (tile: number | null) => void;
}

const ANIMATION_MS = 900;

/** Smallest on-screen size of a control-grid cell, so its number stays readable. */
const MIN_GRID_CELL_PX = 10;
const GRID_CELL_TILES = [2, 4, 5, 8, 10, 16, 20, 25, 32, 40, 50, 64, 80, 100, 128, 200];
const EMPTY_CELL = 255;

/** Grid cell size in tiles: the smallest "nice" size at least MIN_GRID_CELL_PX on screen. */
function gridCellTiles(tilePx: number) {
    return GRID_CELL_TILES.find(n => n * tilePx >= MIN_GRID_CELL_PX) ?? GRID_CELL_TILES[GRID_CELL_TILES.length - 1];
}

/** Overlay resolution: markers drawn on a canvas a few times larger than the map. */
function overlayScale(width: number) {
    return Math.max(1, Math.min(8, Math.ceil(2000 / width)));
}

function GameMap(props: GameMapProps) {
    const { game, memory, revision, layer, empires, cities, queue, previewTiles, animation } = props;
    const width = game.width();
    const height = game.height();
    const scale = overlayScale(width);

    const terrainRef = useRef<HTMLCanvasElement>(null);
    const ownerRef = useRef<HTMLCanvasElement>(null);
    const overlayRef = useRef<HTMLCanvasElement>(null);
    const gridRef = useRef<HTMLCanvasElement>(null);
    const lastHover = useRef<number | null>(null);
    const frameRef = useRef<HTMLDivElement>(null);
    const [size, setSize] = useState<{ width: number; height: number } | null>(null);

    // Fit the map inside the frame at the map's exact aspect ratio. Done in JS because CSS
    // aspect-ratio plus max-width/max-height lets the map overflow (and get distorted) when the
    // available space is narrower than the map's proportions.
    useLayoutEffect(() => {
        const frame = frameRef.current;
        if (!frame) return;
        const fit = () => {
            const { width: fw, height: fh } = frame.getBoundingClientRect();
            if (fw <= 0 || fh <= 0) return;
            const scaleToFit = Math.min(fw / width, fh / height);
            setSize({ width: Math.floor(width * scaleToFit), height: Math.floor(height * scaleToFit) });
        };
        fit();
        const observer = new ResizeObserver(fit);
        observer.observe(frame);
        return () => observer.disconnect();
    }, [width, height]);

    // Terrain never changes during a game.
    useEffect(() => {
        const ctx = terrainRef.current?.getContext('2d');
        if (!ctx) return;
        game.render_terrain();
        const data = new Uint8ClampedArray(memory.buffer, game.terrain_ptr(), width * height * 4);
        ctx.putImageData(new ImageData(new Uint8ClampedArray(data), width, height), 0, 0);
    }, [game, memory, width, height]);

    // Territory: redraw from the engine. While a claim animation runs, the canvas still shows the
    // previous turn and the animation paints the new claims; the final redraw happens after it.
    useEffect(() => {
        if (animation) return;
        const ctx = ownerRef.current?.getContext('2d');
        if (!ctx) return;
        let ptr: number;
        if (layer === 'control') {
            game.render_control();
            ptr = game.control_ptr();
        } else {
            game.render_ownership();
            ptr = game.ownership_ptr();
        }
        const data = new Uint8ClampedArray(memory.buffer, ptr, width * height * 4);
        ctx.putImageData(new ImageData(new Uint8ClampedArray(data), width, height), 0, 0);
    }, [game, memory, width, height, revision, animation, layer]);

    // Claim animation: paint the last turn's claims onto the territory layer in claim order.
    useEffect(() => {
        const ctx = ownerRef.current?.getContext('2d');
        // Claims are animated in empire colours, so only on the territory layer.
        if (!ctx || !animation || animation.length === 0 || layer === 'control') {
            if (animation) props.onAnimationDone();
            return;
        }
        const colors = new Map(empires.map(e => [e.seat, e.color]));
        const image = ctx.getImageData(0, 0, width, height);
        const pixels = new Uint32Array(image.data.buffer);
        const total = animation.length / 2;
        const start = performance.now();
        let painted = 0;
        let frame = 0;

        const step = (now: number) => {
            const target = Math.min(total, Math.ceil(((now - start) / ANIMATION_MS) * total));
            for (; painted < target; painted++) {
                pixels[animation[painted * 2 + 1]] = colors.get(animation[painted * 2]) ?? 0xffffffff;
            }
            ctx.putImageData(image, 0, 0);
            if (painted < total) {
                frame = requestAnimationFrame(step);
            } else {
                props.onAnimationDone();
            }
        };
        frame = requestAnimationFrame(step);
        return () => cancelAnimationFrame(frame);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [animation]);

    // Overlay: order preview, queued targets, cities.
    useEffect(() => {
        const canvas = overlayRef.current;
        const ctx = canvas?.getContext('2d');
        if (!canvas || !ctx) return;
        ctx.clearRect(0, 0, canvas.width, canvas.height);

        // Preview of tiles the queued orders would claim.
        ctx.fillStyle = 'rgba(255, 255, 255, 0.45)';
        for (const tile of previewTiles) {
            ctx.fillRect((tile % width) * scale, Math.floor(tile / width) * scale, scale, scale);
        }

        const centre = (tile: number): [number, number] =>
            [((tile % width) + 0.5) * scale, (Math.floor(tile / width) + 0.5) * scale];
        const markerSize = Math.max(4, scale * 1.5);

        // Queued order targets.
        ctx.lineWidth = Math.max(1.5, scale / 3);
        for (const order of queue) {
            const tile = 'PlaceCapital' in order ? order.PlaceCapital.tile
                : 'Expand' in order ? order.Expand.target : order.BuildCity.tile;
            const [x, y] = centre(tile);
            ctx.strokeStyle = '#ffffff';
            ctx.beginPath();
            if ('Expand' in order) {
                ctx.moveTo(x - markerSize, y - markerSize); ctx.lineTo(x + markerSize, y + markerSize);
                ctx.moveTo(x + markerSize, y - markerSize); ctx.lineTo(x - markerSize, y + markerSize);
            } else {
                ctx.arc(x, y, markerSize, 0, Math.PI * 2);
            }
            ctx.stroke();
        }

        // Cities: capitals larger, filled with the owner's colour.
        const colors = new Map(empires.map(e => [e.seat, colorIntToHex(e.color)]));
        for (const city of cities) {
            const [x, y] = centre(city.tile);
            const size = city.isCapital ? markerSize * 1.2 : markerSize * 0.8;
            ctx.fillStyle = colors.get(city.owner) ?? '#fff';
            ctx.strokeStyle = '#000';
            ctx.lineWidth = Math.max(1, scale / 4);
            ctx.beginPath();
            if (city.isCapital) {
                for (let i = 0; i < 10; i++) {
                    const r = i % 2 === 0 ? size : size / 2;
                    const a = -Math.PI / 2 + (i * Math.PI) / 5;
                    ctx.lineTo(x + r * Math.cos(a), y + r * Math.sin(a));
                }
                ctx.closePath();
            } else {
                ctx.rect(x - size / 2, y - size / 2, size, size);
            }
            ctx.fill();
            ctx.stroke();
        }
    }, [previewTiles, queue, cities, empires, width, scale, revision]);

    // Control grid: median control of the owned tiles in each cell, drawn at screen resolution.
    useEffect(() => {
        const canvas = gridRef.current;
        const ctx = canvas?.getContext('2d');
        if (!canvas || !ctx || !size) return;
        const dpr = window.devicePixelRatio || 1;
        canvas.width = Math.round(size.width * dpr);
        canvas.height = Math.round(size.height * dpr);
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect(0, 0, size.width, size.height);
        if (layer !== 'control' || animation) return;

        const tilePx = size.width / width;
        const cell = gridCellTiles(tilePx);
        const cellPx = cell * tilePx;
        const cols = Math.ceil(width / cell);
        const rows = Math.ceil(height / cell);
        const medians = game.control_grid(cell);

        // Faint grid lines over the whole map.
        ctx.strokeStyle = 'rgba(255, 255, 255, 0.22)';
        ctx.lineWidth = 1;
        ctx.beginPath();
        for (let c = 1; c < cols; c++) {
            const x = Math.round(c * cellPx) + 0.5;
            ctx.moveTo(x, 0); ctx.lineTo(x, size.height);
        }
        for (let r = 1; r < rows; r++) {
            const y = Math.round(r * cellPx) + 0.5;
            ctx.moveTo(0, y); ctx.lineTo(size.width, y);
        }
        ctx.stroke();

        // Median numbers in cells that contain owned tiles.
        const fontPx = Math.max(9, Math.min(14, cellPx * 0.42));
        ctx.font = `600 ${fontPx}px sans-serif`;
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.lineJoin = 'round';
        for (let r = 0; r < rows; r++) {
            for (let c = 0; c < cols; c++) {
                const value = medians[r * cols + c];
                if (value === EMPTY_CELL) continue;
                // Centre of the part of the cell that lies on the map (edge cells can be partial).
                const x0 = c * cellPx, y0 = r * cellPx;
                const x = (x0 + Math.min(x0 + cellPx, size.width)) / 2;
                const y = (y0 + Math.min(y0 + cellPx, size.height)) / 2;
                ctx.strokeStyle = 'rgba(0, 0, 0, 0.85)';
                ctx.lineWidth = 3;
                ctx.strokeText(String(value), x, y);
                ctx.fillStyle = '#fff';
                ctx.fillText(String(value), x, y);
            }
        }

        // Cell size label.
        const label = `grid cell: ${cell}×${cell} tiles · median control of owned tiles`;
        ctx.font = '600 12px sans-serif';
        ctx.textAlign = 'left';
        ctx.textBaseline = 'top';
        const w = ctx.measureText(label).width;
        ctx.fillStyle = 'rgba(0, 0, 0, 0.6)';
        ctx.fillRect(6, 6, w + 12, 20);
        ctx.fillStyle = '#fff';
        ctx.fillText(label, 12, 10);
    }, [game, layer, size, width, height, revision, animation]);

    const tileAt = (e: React.MouseEvent<HTMLDivElement>): number | null => {
        const rect = e.currentTarget.getBoundingClientRect();
        const x = Math.floor(((e.clientX - rect.left) / rect.width) * width);
        const y = Math.floor(((e.clientY - rect.top) / rect.height) * height);
        if (x < 0 || y < 0 || x >= width || y >= height) return null;
        return y * width + x;
    };

    const canvasStyle: React.CSSProperties = {
        position: 'absolute', inset: 0, width: '100%', height: '100%', imageRendering: 'pixelated',
    };

    return (
        <div className="game-map-frame" ref={frameRef}>
        <div
            className="game-map"
            style={size ? { width: size.width, height: size.height } : { visibility: 'hidden' }}
            onClick={e => {
                const tile = tileAt(e);
                if (tile !== null) props.onTileClick(tile);
            }}
            onMouseMove={e => {
                const tile = tileAt(e);
                if (tile !== lastHover.current) {
                    lastHover.current = tile;
                    props.onTileHover(tile);
                }
            }}
            onMouseLeave={() => {
                lastHover.current = null;
                props.onTileHover(null);
            }}
        >
            <canvas ref={terrainRef} width={width} height={height} style={canvasStyle} />
            <canvas ref={ownerRef} width={width} height={height} style={{ ...canvasStyle, opacity: 0.7 }} />
            <canvas ref={overlayRef} width={width * scale} height={height * scale}
                style={{ ...canvasStyle, imageRendering: 'auto' }} />
            <canvas ref={gridRef} style={{ ...canvasStyle, imageRendering: 'auto', pointerEvents: 'none' }} />
        </div>
        </div>
    );
}

export default GameMap;

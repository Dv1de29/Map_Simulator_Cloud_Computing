import { useEffect, useRef } from 'react';
import type { Game } from 'rust_simulator';
import type { CityInfo, EmpireInfo, Order } from './types';
import { colorIntToHex } from './describe';

interface GameMapProps {
    game: Game;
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

/** Overlay resolution: markers drawn on a canvas a few times larger than the map. */
function overlayScale(width: number) {
    return Math.max(1, Math.min(8, Math.ceil(2000 / width)));
}

function GameMap(props: GameMapProps) {
    const { game, memory, revision, empires, cities, queue, previewTiles, animation } = props;
    const width = game.width();
    const height = game.height();
    const scale = overlayScale(width);

    const terrainRef = useRef<HTMLCanvasElement>(null);
    const ownerRef = useRef<HTMLCanvasElement>(null);
    const overlayRef = useRef<HTMLCanvasElement>(null);
    const lastHover = useRef<number | null>(null);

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
        game.render_ownership();
        const data = new Uint8ClampedArray(memory.buffer, game.ownership_ptr(), width * height * 4);
        ctx.putImageData(new ImageData(new Uint8ClampedArray(data), width, height), 0, 0);
    }, [game, memory, width, height, revision, animation]);

    // Claim animation: paint the last turn's claims onto the territory layer in claim order.
    useEffect(() => {
        const ctx = ownerRef.current?.getContext('2d');
        if (!ctx || !animation || animation.length === 0) {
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
        <div
            className="game-map"
            style={{ aspectRatio: `${width} / ${height}` }}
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
        </div>
    );
}

export default GameMap;

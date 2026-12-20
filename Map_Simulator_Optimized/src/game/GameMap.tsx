/**
 * The game map: composes the pieces in ./map.
 *
 *   MapProvider            shared state: engine handle, frame size, zoom/pan (map/context.ts)
 *   └ MapViewport          the clipped frame; wheel/drag/pinch and tile hover/click
 *     ├ MapSpace           zoomed/panned by a CSS transform; one pixel per tile
 *     │ ├ TerrainLayer
 *     │ ├ ColorLayer       territory or control colours, plus the end-of-turn claim animation
 *     │ ├ EmpireBordersLayer every empire's border in black
 *     │ ├ PreviewLayer     tiles the queued orders would claim
 *     │ └ BorderLayer      border parts by stance, the part being dragged, the border hint
 *     ├ *Overlay           screen-resolution canvases (grid, markers, drag line): same size at every zoom
 *     └ ZoomControls
 *
 * To add a map-space layer, add a component under MapSpace that reads useMapData(). To add
 * something drawn at screen resolution, add an overlay that renders <ScreenCanvas draw={...} />.
 * Tunable numbers live in map/constants.ts; viewport maths in map/viewport.ts.
 */
import { useMemo } from 'react';
import type { Game } from 'rust_simulator';
import type { CityInfo, EmpireInfo, Order } from './types';
import { MapProvider } from './map/MapProvider';
import { MapViewport } from './map/components/MapViewport';
import { MapSpace } from './map/components/MapSpace';
import { ZoomControls } from './map/components/ZoomControls';
import { TerrainLayer } from './map/layers/TerrainLayer';
import { ColorLayer } from './map/layers/ColorLayer';
import { PreviewLayer } from './map/layers/PreviewLayer';
import { EmpireBordersLayer } from './map/layers/EmpireBordersLayer';
import { BorderLayer } from './map/layers/BorderLayer';
import { BorderDragOverlay } from './map/overlays/BorderDragOverlay';
import { useBorderDrag } from './map/hooks/useBorderDrag';
import type { BorderPart } from './map/borderParts';
import { ControlGridOverlay } from './map/overlays/ControlGridOverlay';
import { OrderMarkersOverlay } from './map/overlays/OrderMarkersOverlay';
import { CityMarkersOverlay } from './map/overlays/CityMarkersOverlay';
import type { MapLayerMode } from './map/types';

export type { MapLayerMode } from './map/types';

interface GameMapProps {
    game: Game;
    /** What the colour layer shows: empire colours, or zone of control (red low → green full). */
    layer: MapLayerMode;
    /** Empire whose relations the diplomacy layer shows (default: seat 0). */
    diplomacySeat?: number;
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
    onTileRightClick?: (tile: number, clientX: number, clientY: number) => void;
    /** The player's seat (border selection works on their border). */
    seat: number;
    /** Border tool active: dragging along the border selects a part instead of panning. */
    selectingBorder: boolean;
    borderParts: BorderPart[];
    selectedPartId: number | null;
    onBorderDrawn: (tiles: number[]) => void;
}

const NO_TILES = new Uint32Array();

function GameMap(props: GameMapProps) {
    const { game, memory, revision, layer, empires, cities, queue, previewTiles, animation } = props;
    const { seat, selectingBorder, borderParts, selectedPartId } = props;
    const { api: borderDrag, preview: drag } = useBorderDrag(game, seat, selectingBorder, props.onBorderDrawn);
    // The whole border, shown faintly while selecting so the player sees where to drag.
    const border = useMemo(
        () => (selectingBorder ? game.border_tiles(seat) : NO_TILES),
        // eslint-disable-next-line react-hooks/exhaustive-deps
        [game, seat, selectingBorder, revision]);

    return (
        <MapProvider game={game} memory={memory} revision={revision}>
            <MapViewport onTileClick={props.onTileClick} onTileHover={props.onTileHover}
                onTileRightClick={props.onTileRightClick} borderDrag={borderDrag}>
                <MapSpace>
                    <TerrainLayer />
                    <ColorLayer layer={layer} diplomacySeat={props.diplomacySeat ?? 0} empires={empires} animation={animation}
                        onAnimationDone={props.onAnimationDone} />
                    <EmpireBordersLayer hidden={animation !== null} />
                    <PreviewLayer tiles={previewTiles} />
                    <BorderLayer border={border} parts={borderParts} selectedId={selectedPartId} drag={drag} />
                </MapSpace>
                {layer === 'control' && !animation && <ControlGridOverlay />}
                <OrderMarkersOverlay queue={queue} />
                <CityMarkersOverlay cities={cities} empires={empires} />
                {drag && <BorderDragOverlay drag={drag} />}
                <ZoomControls />
            </MapViewport>
        </MapProvider>
    );
}

export default GameMap;

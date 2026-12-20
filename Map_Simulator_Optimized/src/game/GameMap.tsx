/**
 * The game map: composes the pieces in ./map.
 *
 *   MapProvider            shared state: engine handle, frame size, zoom/pan (map/context.ts)
 *   └ MapViewport          the clipped frame; wheel/drag/pinch and tile hover/click
 *     ├ MapSpace           zoomed/panned by a CSS transform; one pixel per tile
 *     │ ├ TerrainLayer
 *     │ ├ ColorLayer       territory or control colours, plus the end-of-turn claim animation
 *     │ └ PreviewLayer     tiles the queued orders would claim
 *     ├ *Overlay           screen-resolution canvases (grid, markers): same size at every zoom
 *     └ ZoomControls
 *
 * To add a map-space layer, add a component under MapSpace that reads useMapData(). To add
 * something drawn at screen resolution, add an overlay that renders <ScreenCanvas draw={...} />.
 * Tunable numbers live in map/constants.ts; viewport maths in map/viewport.ts.
 */
import type { Game } from 'rust_simulator';
import type { CityInfo, EmpireInfo, Order } from './types';
import { MapProvider } from './map/MapProvider';
import { MapViewport } from './map/components/MapViewport';
import { MapSpace } from './map/components/MapSpace';
import { ZoomControls } from './map/components/ZoomControls';
import { TerrainLayer } from './map/layers/TerrainLayer';
import { ColorLayer } from './map/layers/ColorLayer';
import { PreviewLayer } from './map/layers/PreviewLayer';
import { ControlGridOverlay } from './map/overlays/ControlGridOverlay';
import { OrderMarkersOverlay } from './map/overlays/OrderMarkersOverlay';
import { CityMarkersOverlay } from './map/overlays/CityMarkersOverlay';
import type { MapLayerMode } from './map/types';

export type { MapLayerMode } from './map/types';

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

function GameMap(props: GameMapProps) {
    const { game, memory, revision, layer, empires, cities, queue, previewTiles, animation } = props;
    return (
        <MapProvider game={game} memory={memory} revision={revision}>
            <MapViewport onTileClick={props.onTileClick} onTileHover={props.onTileHover}>
                <MapSpace>
                    <TerrainLayer />
                    <ColorLayer layer={layer} empires={empires} animation={animation}
                        onAnimationDone={props.onAnimationDone} />
                    <PreviewLayer tiles={previewTiles} />
                </MapSpace>
                {layer === 'control' && !animation && <ControlGridOverlay />}
                <OrderMarkersOverlay queue={queue} />
                <CityMarkersOverlay cities={cities} empires={empires} />
                <ZoomControls />
            </MapViewport>
        </MapProvider>
    );
}

export default GameMap;

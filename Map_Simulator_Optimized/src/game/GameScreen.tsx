import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Game } from 'rust_simulator';

import { useSettingsController, useSettingsSelector } from '../context/Context';
import Slider from '../components/Slider';
import GameMap, { type MapLayerMode } from './GameMap';
import { addBorderPart, STANCE_COLOR, STANCES, type BorderPart } from './map/borderParts';
import { colorIntToHex, coords, describeEvent, describeOrder, describeResult, describeTile } from './describe';
import type {
    CityInfo, DiplomacyInfo, EmpireInfo, Order, OrderReport, PreviewResult, RulesInfo, Stance, TileInfo, TurnResult,
} from './types';
import { DiplomacyMenu } from './diplomacy/DiplomacyMenu';
import { DiplomacyPanel } from './diplomacy/DiplomacyPanel';
import { actionOrder, queuedAction, type DiplomacyAction } from './diplomacy/diplomacyOrders';
import SetupScreen, { type StartedGame } from './setup/SetupScreen';
import { decodeSave, encodeSave, SAVE_FILE_EXTENSION } from './io/saveFile';
import { downloadFile, fileSafe, pickTextFile } from './io/files';
import { initialSetupForm, type SetupForm } from './setup/drafts';
import '../styles/GameScreen.css';

/** Orders shown while the order list is collapsed (the most recent ones). */
const COLLAPSED_ORDERS = 5;

const SAVE_KEY = 'mapsim.savedGame';

/** The active map tool; null = none (the map only pans, zooms and shows tile info). */
type Tool = 'capital' | 'border' | 'city' | null;

function GameScreen() {
    const isSystemReady = useSettingsSelector(s => s.isSystemReady);
    const controller = useSettingsController();
    const memory = controller.memory;

    const gameRef = useRef<Game | null>(null);
    const [revision, setRevision] = useState(0);
    const [setupForm, setSetupForm] = useState<SetupForm>(initialSetupForm);
    // Empire names by seat (the engine doesn't store names) and the seat you play.
    const [names, setNames] = useState<string[]>([]);
    const [playerSeat, setPlayerSeat] = useState(0);
    const [error, setError] = useState<string | null>(null);

    const [tool, setTool] = useState<Tool>('capital');
    // Gold cap for this turn's expansion; capped by the gold left, so the default means "all of it".
    const [budget, setBudget] = useState(Number.MAX_SAFE_INTEGER);
    // Capital and city orders. Border parts and the Expand order are kept separately (below).
    const [queue, setQueue] = useState<Order[]>([]);
    const [ordersExpanded, setOrdersExpanded] = useState(false);
    // Border parts marked this turn; they're turned into orders and cleared after the turn.
    const [parts, setParts] = useState<BorderPart[]>([]);
    const [selectedPartId, setSelectedPartId] = useState<number | null>(null);
    const nextPartId = useRef(1);
    const [preview, setPreview] = useState<{ result: PreviewResult | null; tiles: Uint32Array }>(
        { result: null, tiles: new Uint32Array() });
    const [lastTurn, setLastTurn] = useState<{ result: TurnResult; orders: Order[] } | null>(null);
    const [animation, setAnimation] = useState<Uint32Array | null>(null);
    const [hover, setHover] = useState<{ tile: number; info: TileInfo } | null>(null);
    const [layer, setLayer] = useState<MapLayerMode>('territory');
    // Diplomacy menu opened by right-clicking another empire's tile.
    const [menu, setMenu] = useState<{ seat: number; x: number; y: number } | null>(null);
    // Empire whose relations the Diplomacy view shows; null = your own.
    const [diplomacyPick, setDiplomacyPick] = useState<number | null>(null);

    const game = gameRef.current;
    const bump = () => setRevision(r => r + 1);

    // Read-only views of the game, refreshed after every change.
    const info = useMemo(() => {
        if (!game) return null;
        return {
            empires: JSON.parse(game.empires_json()) as EmpireInfo[],
            cities: JSON.parse(game.cities_json()) as CityInfo[],
            rules: JSON.parse(game.rules_json()) as RulesInfo,
            turn: game.turn(),
            winners: Array.from(game.winners()),
            diplomacy: JSON.parse(game.diplomacy_json(playerSeat)) as DiplomacyInfo | null,
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [game, revision, playerSeat]);

    const me = info?.empires[playerSeat];
    const hasCapital = me?.capitalTile != null;
    // Gold usable this turn: income is collected before orders are paid for.
    const available = me ? me.treasury + me.income : 0;
    // Army usable this turn: raised (up to the cap) before expansion.
    const armyAvailable = me ? Math.min(me.army + me.armyIncome, me.armyCap) : 0;
    const cityCost = info?.rules.rules.city_cost ?? 0;
    const cityGold = queue.filter(o => 'BuildCity' in o).length * cityCost;
    const expandMax = Math.max(0, available - cityGold);
    const hasAttack = parts.some(p => p.stance === 'Attack');
    const expandBudget = hasAttack ? Math.min(budget, expandMax) : 0;
    const reserved = cityGold + expandBudget;
    const remaining = Math.max(0, available - reserved);
    const selectedPart = parts.find(p => p.id === selectedPartId) ?? null;
    const diplomacySeat = diplomacyPick !== null && info?.empires[diplomacyPick] ? diplomacyPick : playerSeat;

    // Everything sent for this turn: capital/cities, then the border parts, then one Expand that
    // grows from the Attack parts.
    const orders = useMemo<Order[]>(() => [
        ...queue,
        ...parts.map(p => ({ SetBorder: { tiles: p.tiles, stance: p.stance } })),
        ...(hasAttack ? [{ Expand: { budget: expandBudget } }] : []),
    ], [queue, parts, hasAttack, expandBudget]);

    // Re-run the preview whenever the orders change.
    useEffect(() => {
        if (!game || game.is_over()) return;
        try {
            const result = JSON.parse(game.preview(playerSeat, JSON.stringify(orders))) as PreviewResult;
            setPreview({ result, tiles: game.preview_claims() });
        } catch (e) {
            console.warn('Preview failed', e);
            setPreview({ result: null, tiles: new Uint32Array() });
        }
    }, [game, orders, revision, playerSeat]);

    // Default tool follows the game phase.
    useEffect(() => {
        setTool(hasCapital ? 'border' : 'capital');
    }, [hasCapital]);

    // A new border part starts as Attack and becomes the selected part.
    const onBorderDrawn = useCallback((tiles: number[]) => {
        const id = nextPartId.current++;
        setParts(ps => addBorderPart(ps, { id, tiles, stance: 'Attack' }));
        setSelectedPartId(id);
    }, []);

    const setStance = (stance: Stance) => {
        setParts(ps => ps.map(p => (p.id === selectedPartId ? { ...p, stance } : p)));
    };

    const clearTurnOrders = () => {
        setQueue([]);
        setParts([]);
        setSelectedPartId(null);
    };

    useEffect(() => () => gameRef.current?.free(), []);

    const replaceGame = (next: Game) => {
        gameRef.current?.free();
        gameRef.current = next;
        clearTurnOrders();
        setLastTurn(null);
        setAnimation(null);
        setHover(null);
        setDiplomacyPick(null);
        bump();
    };

    const startGame = ({ game: next, names: seatNames, playerSeat }: StartedGame) => {
        setError(null);
        setNames(seatNames);
        setPlayerSeat(playerSeat);
        replaceGame(next);
    };

    const playTurn = () => {
        if (!game) return;
        try {
            const result = JSON.parse(game.play_turn_with_bots(JSON.stringify([[playerSeat, orders]]))) as TurnResult;
            setLastTurn({ result, orders });
            setAnimation(game.claims());
            clearTurnOrders(); // border parts last one turn
            bump();
        } catch (e) {
            setError(String(e));
        }
    };

    // Clicking the active tool's button deselects it.
    const toggleTool = (next: Exclude<Tool, null>) => setTool(t => (t === next ? null : next));

    const onTileClick = (tile: number) => {
        if (!game) return;
        // In the Diplomacy view a click picks whose relations are shown (neutral land: your own).
        if (layer === 'diplomacy') {
            const owner = (JSON.parse(game.tile_json(tile)) as TileInfo | null)?.owner ?? null;
            setDiplomacyPick(owner);
            return;
        }
        if (game.is_over() || tool === null) return;
        if (tool === 'capital') {
            setQueue(q => [...q.filter(o => !('PlaceCapital' in o)), { PlaceCapital: { tile } }]);
        } else if (tool === 'border') {
            // A click (not a drag) selects the part under it, or clears the selection.
            setSelectedPartId(parts.find(p => p.tiles.includes(tile))?.id ?? null);
        } else if (tool === 'city') {
            setQueue(q => [...q, { BuildCity: { tile } }]);
        }
        setError(null);
    };

    const onTileRightClick = (tile: number, x: number, y: number) => {
        if (!game || game.is_over()) return;
        const owner = (JSON.parse(game.tile_json(tile)) as TileInfo | null)?.owner ?? null;
        setMenu(owner !== null && owner !== playerSeat ? { seat: owner, x, y } : null);
    };

    // Queue a diplomacy action towards `target`, or cancel it if it's already queued.
    const toggleDiplomacy = (action: DiplomacyAction, target: number) => {
        setQueue(q => {
            const isTarget = (o: Order) => queuedAction([o], target) !== null;
            return queuedAction(q, target) === action ? q.filter(o => !isTarget(o)) : [...q.filter(o => !isTarget(o)), actionOrder(action, target)];
        });
    };

    // Answer a proposal; choosing the same answer again cancels it.
    const respond = (proposal: number, accept: boolean) => {
        setQueue(q => {
            const same = (o: Order) => 'RespondProposal' in o && o.RespondProposal.proposal === proposal;
            const prev = q.find(same);
            const rest = q.filter(o => !same(o));
            return prev && 'RespondProposal' in prev && prev.RespondProposal.accept === accept
                ? rest : [...rest, { RespondProposal: { proposal, accept } }];
        });
    };

    const onTileHover = (tile: number | null) => {
        if (!game || tile === null) return setHover(null);
        setHover({ tile, info: JSON.parse(game.tile_json(tile)) as TileInfo });
    };

    const openSave = (text: string) => {
        const loaded = decodeSave(text);
        setNames(loaded.names);
        setPlayerSeat(loaded.playerSeat);
        replaceGame(loaded.game);
        setError(null);
    };

    const saveGame = () => {
        if (!game) return;
        try {
            localStorage.setItem(SAVE_KEY, encodeSave(game, names, playerSeat));
            setError(null);
        } catch (e) {
            setError(`Couldn't save: ${e}`);
        }
    };

    const loadGame = () => {
        const saved = localStorage.getItem(SAVE_KEY);
        if (!saved) return setError('No saved game found.');
        try {
            openSave(saved);
        } catch (e) {
            setError(`Couldn't load: ${e instanceof Error ? e.message : e}`);
        }
    };

    const exportSave = () => {
        if (!game) return;
        const name = fileSafe(names[playerSeat] || 'game');
        downloadFile(`${name}-turn${game.turn()}${SAVE_FILE_EXTENSION}`, encodeSave(game, names, playerSeat));
    };

    const importSave = async () => {
        const text = await pickTextFile('.json,application/json');
        if (text === null) return;
        try {
            openSave(text);
        } catch (e) {
            setError(`Couldn't import save: ${e instanceof Error ? e.message : e}`);
        }
    };

    if (!isSystemReady || !memory) return <div className="game-loading">Loading engine…</div>;

    // ------------------------------------------------------------------ setup screen
    if (!game || !info || !me) {
        return (
            <SetupScreen form={setupForm} setForm={setSetupForm} memory={memory}
                onStart={startGame} onLoad={loadGame} onImportSave={importSave} loadError={error} />
        );
    }

    // ------------------------------------------------------------------ game screen
    const width = game.width();
    const empireName = names[playerSeat] || `Empire ${playerSeat + 1}`;
    const won = info.winners.includes(playerSeat);
    const previewReports = new Map<number, OrderReport>(
        (preview.result?.reports ?? []).map(r => [r.index, r]));

    return (
        <div className="game-page play-page">
            <aside className="settings-aside game-sidebar">
                <div className="hud">
                    <div className="hud-title" style={{ borderColor: colorIntToHex(me.color) }}>{empireName}</div>
                    <div className="hud-grid">
                        <span>Turn</span><b>{info.turn}</b>
                        <span>Gold</span><b>{me.treasury}</b>
                        <span>Income</span><b>+{me.income}</b>
                        <span>Army</span><b>{me.army} / {me.armyCap}</b>
                        <span>Army / turn</span><b>+{me.armyIncome}</b>
                        <span>Land</span><b>{me.landShare}% / {info.rules.victoryPercent}%</b>
                        <span>Tiles</span><b>{me.landTiles}</b>
                        <span>Cities</span><b>{me.cities}</b>
                        <span>Avg. control</span><b>{me.avgControl}</b>
                    </div>
                    <div className="progress">
                        <div style={{ width: `${Math.min(100, (me.landShare / info.rules.victoryPercent) * 100)}%` }} />
                    </div>
                </div>

                {game.is_over() ? (
                    <div className={`banner ${won ? 'won' : 'lost'}`}>
                        <h2>{won ? 'Victory!' : 'Defeat'}</h2>
                        <p>{won ? `${empireName} controls ${me.landShare}% of the land.` : 'Another empire won.'}</p>
                    </div>
                ) : (
                    <>
                        <h3>Orders</h3>
                        <div className="tools">
                            {!hasCapital && (
                                <button className={tool === 'capital' ? 'active' : ''} onClick={() => toggleTool('capital')}>
                                    Place capital
                                </button>
                            )}
                            <button disabled={!hasCapital} className={tool === 'border' ? 'active' : ''} onClick={() => toggleTool('border')}>
                                Border
                            </button>
                            <button disabled={!hasCapital} className={tool === 'city' ? 'active' : ''} onClick={() => toggleTool('city')}>
                                Build city ({cityCost})
                            </button>
                        </div>
                        <p className="hint">
                            {tool === 'capital' && 'Click a land tile to place your capital. It claims the area around it for free.'}
                            {tool === 'border' && 'Drag along your border from one point to another to mark a part of it, then pick its stance under the map. Attack parts expand (and capture enemy land when at war); Hold parts are harder for enemies to capture. Click a part to select it; drag elsewhere to pan.'}
                            {tool === 'city' && 'Click a tile in your territory. Each city adds income every turn.'}
                            {tool === null && 'No tool selected: drag to pan, hover for tile info. Pick a tool above to act on the map.'}
                        </p>
                        {hasCapital && (
                            <div className="sliders">
                                <Slider label="Expansion gold cap" value={Math.min(budget, Math.max(expandMax, 1))}
                                    min={1} max={Math.max(expandMax, 1)} onChange={setBudget} />
                            </div>
                        )}
                        <div className="gold-line">
                            Available this turn: <b>{available}</b> · queued: <b>{reserved}</b> · left: <b>{remaining}</b>
                            <br />Army this turn: <b>{armyAvailable}</b> (expansion uses as much as it needs)
                        </div>

                        <ul className="queue">
                            {orders.length === 0 && <li className="empty">No orders queued.</li>}
                            {orders.length > COLLAPSED_ORDERS && (
                                <li className="more">
                                    <button className="link" onClick={() => setOrdersExpanded(x => !x)}>
                                        {ordersExpanded
                                            ? 'Show only the latest ' + COLLAPSED_ORDERS
                                            : `Show all ${orders.length} orders (${orders.length - COLLAPSED_ORDERS} hidden)`}
                                    </button>
                                </li>
                            )}
                            {orders.map((order, i) => {
                                // Collapsed: only the most recent orders (the end of the list).
                                if (!ordersExpanded && i < orders.length - COLLAPSED_ORDERS) return null;
                                const report = previewReports.get(i);
                                const status = report ? describeResult(report) : null;
                                // Where the order comes from, to remove it (Expand follows the Attack parts).
                                const part = i >= queue.length ? parts[i - queue.length] : undefined;
                                const remove = i < queue.length
                                    ? () => setQueue(q => q.filter((_, j) => j !== i))
                                    : part ? () => {
                                        setParts(ps => ps.filter(p => p.id !== part.id));
                                        if (selectedPartId === part.id) setSelectedPartId(null);
                                    } : null;
                                return (
                                    <li key={part ? `part${part.id}` : i}
                                        className={part && part.id === selectedPartId ? 'selected' : ''}
                                        onClick={part ? () => setSelectedPartId(part.id) : undefined}>
                                        <div>
                                            <div>
                                                {part && <i className="swatch" style={{ background: STANCE_COLOR[part.stance] }} />}
                                                {describeOrder(order, width, names)}
                                            </div>
                                            {status && <div className={status.ok ? 'ok' : 'bad'}>{status.text}</div>}
                                        </div>
                                        {remove && <button onClick={e => { e.stopPropagation(); remove(); }}>✕</button>}
                                    </li>
                                );
                            })}
                        </ul>
                        <button className="primary" disabled={animation !== null} onClick={playTurn}>
                            Play turn {orders.length === 0 ? '(pass)' : ''}
                        </button>
                        {info.diplomacy && (
                            <DiplomacyPanel me={playerSeat} names={names} empires={info.empires}
                                diplomacy={info.diplomacy} queue={queue} onRespond={respond} />
                        )}
                    </>
                )}

                {lastTurn && (
                    <div className="report">
                        <h3>Turn {lastTurn.result.turn - 1} results</h3>
                        {lastTurn.result.events.map((e, i) => {
                            const text = describeEvent(e, playerSeat, names);
                            return text && <div key={`e${i}`} className={text.ok ? 'ok' : 'bad'}>{text.text}</div>;
                        })}
                        {lastTurn.result.reports.filter(r => r.seat === playerSeat).map(r => {
                            const status = describeResult(r);
                            return (
                                <div key={r.index}>
                                    <div>{describeOrder(lastTurn.orders[r.index], width, names)}</div>
                                    <div className={status.ok ? 'ok' : 'bad'}>{status.text}</div>
                                </div>
                            );
                        })}
                    </div>
                )}

                <div className="tile-info">
                    {hover ? `${coords(hover.tile, width)} ${describeTile(hover.info, names)}` : 'Hover the map for tile info'}
                </div>

                <div className="row">
                    <button className="secondary" onClick={saveGame}>Save</button>
                    <button className="secondary" onClick={loadGame}>Load</button>
                    <button className="secondary" onClick={() => { gameRef.current?.free(); gameRef.current = null; bump(); }}>
                        New game
                    </button>
                </div>
                <div className="row">
                    <button className="secondary" onClick={exportSave}>Export save</button>
                    <button className="secondary" onClick={importSave}>Import save</button>
                </div>
                {error && <p className="error">{error}</p>}
            </aside>
            <aside className="map-aside">
                <div className="map-layer-switch">
                    <button className={layer === 'territory' ? 'active' : ''} onClick={() => setLayer('territory')}>
                        Territory
                    </button>
                    <button className={layer === 'control' ? 'active' : ''} onClick={() => setLayer('control')}>
                        Control
                    </button>
                    <button className={layer === 'diplomacy' ? 'active' : ''} onClick={() => setLayer('diplomacy')}>
                        Diplomacy
                    </button>
                    {layer === 'diplomacy' && (
                        <span className="legend">
                            <i style={{ background: '#2f8aff' }} /> {names[diplomacySeat] || `Empire ${diplomacySeat + 1}`}
                            <i style={{ background: '#2ecc4c' }} /> allies
                            <i style={{ background: '#ff3b3b' }} /> at war
                            <i style={{ background: '#808080' }} /> peace
                            <span className="legend-hint">click an empire to select it</span>
                        </span>
                    )}
                    {layer === 'control' && (
                        <span className="legend">
                            <i style={{ background: '#ff2828' }} /> low
                            <i style={{ background: '#ffff28' }} /> medium
                            <i style={{ background: '#28ff28' }} /> full
                        </span>
                    )}
                </div>
                <GameMap
                    game={game}
                    layer={layer}
                    diplomacySeat={diplomacySeat}
                    memory={memory}
                    revision={revision}
                    empires={info.empires}
                    cities={info.cities}
                    queue={queue}
                    previewTiles={preview.tiles}
                    seat={playerSeat}
                    selectingBorder={tool === 'border' && hasCapital && !game.is_over() && layer !== 'diplomacy'}
                    borderParts={parts}
                    selectedPartId={selectedPartId}
                    onBorderDrawn={onBorderDrawn}
                    animation={animation}
                    onAnimationDone={() => setAnimation(null)}
                    onTileClick={onTileClick}
                    onTileHover={onTileHover}
                    onTileRightClick={onTileRightClick}
                />
                {menu && info.diplomacy && info.empires[menu.seat] && (
                    <DiplomacyMenu x={menu.x} y={menu.y} target={info.empires[menu.seat]} me={playerSeat} names={names}
                        diplomacy={info.diplomacy} queue={queue}
                        onToggle={action => toggleDiplomacy(action, menu.seat)} onClose={() => setMenu(null)} />
                )}
                <div className="stance-row">
                    <span className="stance-label">
                        {selectedPart ? `Border part · ${selectedPart.tiles.length} tiles` : 'Select a border part'}
                    </span>
                    {STANCES.map(stance => (
                        <button key={stance}
                            className={selectedPart?.stance === stance ? 'active' : ''}
                            style={{ '--stance': STANCE_COLOR[stance] } as React.CSSProperties}
                            disabled={!selectedPart}
                            onClick={() => setStance(stance)}>
                            {stance}
                        </button>
                    ))}
                </div>
            </aside>
        </div>
    );
}

export default GameScreen;

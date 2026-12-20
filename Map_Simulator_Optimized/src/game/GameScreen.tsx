import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Game } from 'rust_simulator';

import { useSettingsController, useSettingsSelector } from '../context/Context';
import { fetchMap, formatSettings, hexToColorInt } from '../assets/utils';
import { INITIAL_SETTINGS } from '../assets/initials';
import { SlidersSettings, type SettingsValue, type TerrainKey } from '../types/types';
import Slider from '../components/Slider';
import GameMap, { type MapLayerMode } from './GameMap';
import { addBorderPart, STANCE_COLOR, STANCES, type BorderPart } from './map/borderParts';
import { coords, describeOrder, describeResult, describeTile } from './describe';
import type {
    CityInfo, EmpireInfo, GameSetup, Order, OrderReport, PreviewResult, RulesInfo, Stance, TileInfo, TurnResult,
} from './types';
import '../styles/GameScreen.css';

/** Orders shown while the order list is collapsed (the most recent ones). */
const COLLAPSED_ORDERS = 5;

const PLAYER_SEAT = 0;
const SAVE_KEY = 'mapsim.savedGame';

const MAPS: [string, string][] = [
    ['europe', 'Europe'], ['world', 'World'], ['africa', 'Africa'], ['east_asia', 'East Asia'],
    ['middle_east', 'Middle East'], ['south_america', 'South America'],
    ['west_mediteranean', 'West Mediterranean'], ['scandinavia', 'Scandinavia'],
];
const TERRAINS: TerrainKey[] = ['plain', 'forest', 'river', 'desert', 'water', 'mountain', 'ice'];

type Tool = 'capital' | 'border' | 'city';

interface SetupForm {
    map: string;
    name: string;
    color: string;
    costs: SettingsValue;
    victoryPercent: number;
    startingTreasury: number;
    startingArmy: number;
}

function GameScreen() {
    const isSystemReady = useSettingsSelector(s => s.isSystemReady);
    const controller = useSettingsController();
    const memory = controller.memory;

    const gameRef = useRef<Game | null>(null);
    const [revision, setRevision] = useState(0);
    const [setup, setSetup] = useState<SetupForm>({
        map: 'europe', name: 'My Empire', color: '#E0442B', costs: INITIAL_SETTINGS,
        victoryPercent: 40, startingTreasury: 100, startingArmy: 50,
    });
    const [empireName, setEmpireName] = useState('My Empire');
    const [loading, setLoading] = useState(false);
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
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [game, revision]);

    const me = info?.empires[PLAYER_SEAT];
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
            const result = JSON.parse(game.preview(PLAYER_SEAT, JSON.stringify(orders))) as PreviewResult;
            setPreview({ result, tiles: game.preview_claims() });
        } catch (e) {
            console.warn('Preview failed', e);
            setPreview({ result: null, tiles: new Uint32Array() });
        }
    }, [game, orders, revision]);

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
        bump();
    };

    const startGame = async () => {
        setLoading(true);
        setError(null);
        try {
            const mapText = await fetchMap(setup.map);
            if (!mapText) throw new Error(`Couldn't load map "${setup.map}"`);
            const gameSetup: GameSetup = {
                players: [{ color: hexToColorInt(setup.color) >>> 0, costs: Array.from(formatSettings(setup.costs)) }],
                victoryPercent: setup.victoryPercent,
                startingTreasury: setup.startingTreasury,
                startingArmy: setup.startingArmy,
                seed: Math.floor(Math.random() * 2 ** 31),
            };
            setEmpireName(setup.name || 'My Empire');
            replaceGame(Game.new(mapText, undefined, JSON.stringify(gameSetup)));
        } catch (e) {
            setError(String(e));
        } finally {
            setLoading(false);
        }
    };

    const playTurn = () => {
        if (!game) return;
        try {
            const result = JSON.parse(game.play_turn(JSON.stringify([[PLAYER_SEAT, orders]]))) as TurnResult;
            setLastTurn({ result, orders });
            setAnimation(game.claims());
            clearTurnOrders(); // border parts last one turn
            bump();
        } catch (e) {
            setError(String(e));
        }
    };

    const onTileClick = (tile: number) => {
        if (!game || game.is_over()) return;
        if (tool === 'capital') {
            setQueue(q => [...q.filter(o => !('PlaceCapital' in o)), { PlaceCapital: { tile } }]);
        } else if (tool === 'border') {
            // A click (not a drag) selects the part under it, or clears the selection.
            setSelectedPartId(parts.find(p => p.tiles.includes(tile))?.id ?? null);
        } else {
            setQueue(q => [...q, { BuildCity: { tile } }]);
        }
        setError(null);
    };

    const onTileHover = (tile: number | null) => {
        if (!game || tile === null) return setHover(null);
        setHover({ tile, info: JSON.parse(game.tile_json(tile)) as TileInfo });
    };

    const saveGame = () => {
        if (!game) return;
        const bytes = game.save();
        let binary = '';
        for (let i = 0; i < bytes.length; i += 0x8000) {
            binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
        }
        try {
            localStorage.setItem(SAVE_KEY, JSON.stringify({ name: empireName, data: btoa(binary) }));
            setError(null);
        } catch (e) {
            setError(`Couldn't save: ${e}`);
        }
    };

    const loadGame = () => {
        const saved = localStorage.getItem(SAVE_KEY);
        if (!saved) return setError('No saved game found.');
        try {
            const { name, data } = JSON.parse(saved) as { name: string; data: string };
            const binary = atob(data);
            const bytes = Uint8Array.from(binary, c => c.charCodeAt(0));
            setEmpireName(name);
            replaceGame(Game.load(bytes));
        } catch (e) {
            setError(`Couldn't load: ${e}`);
        }
    };

    if (!isSystemReady || !memory) return <div className="game-loading">Loading engine…</div>;

    // ------------------------------------------------------------------ setup screen
    if (!game || !info || !me) {
        return (
            <div className="game-page play-page">
                <aside className="settings-aside game-sidebar">
                    <h2>New game</h2>
                    <label className="field">
                        <span>Map</span>
                        <select value={setup.map} onChange={e => setSetup({ ...setup, map: e.target.value })}>
                            {MAPS.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
                        </select>
                    </label>
                    <label className="field">
                        <span>Empire name</span>
                        <input value={setup.name} onChange={e => setSetup({ ...setup, name: e.target.value })} />
                    </label>
                    <label className="field">
                        <span>Colour</span>
                        <input type="color" value={setup.color} onChange={e => setSetup({ ...setup, color: e.target.value })} />
                    </label>

                    <h3>Terrain costs</h3>
                    <p className="hint">Gold to expand onto each terrain. Fixed for the whole game.</p>
                    <div className="sliders">
                        {TERRAINS.map(key => (
                            <Slider key={key} label={SlidersSettings[key].label} value={setup.costs[key]}
                                min={SlidersSettings[key].min} max={SlidersSettings[key].max}
                                onChange={v => setSetup({ ...setup, costs: { ...setup.costs, [key]: v } })} />
                        ))}
                    </div>

                    <h3>Game settings</h3>
                    <div className="sliders">
                        <Slider label="Victory: % of land" value={setup.victoryPercent} min={1} max={100}
                            onChange={v => setSetup({ ...setup, victoryPercent: v })} />
                        <Slider label="Starting gold" value={setup.startingTreasury} min={0} max={5000} step={50}
                            onChange={v => setSetup({ ...setup, startingTreasury: v })} />
                        <Slider label="Starting army" value={setup.startingArmy} min={0} max={1000} step={10}
                            onChange={v => setSetup({ ...setup, startingArmy: v })} />
                    </div>
                    <p className="hint">Single player for now: computer opponents come later.</p>

                    <button className="primary" disabled={loading} onClick={startGame}>
                        {loading ? 'Loading…' : 'Start game'}
                    </button>
                    <button className="secondary" onClick={loadGame}>Load saved game</button>
                    {error && <p className="error">{error}</p>}
                </aside>
                <aside className="map-aside game-placeholder">
                    <p>Choose your settings and start a game.</p>
                </aside>
            </div>
        );
    }

    // ------------------------------------------------------------------ game screen
    const width = game.width();
    const won = info.winners.includes(PLAYER_SEAT);
    const previewReports = new Map<number, OrderReport>(
        (preview.result?.reports ?? []).map(r => [r.index, r]));

    return (
        <div className="game-page play-page">
            <aside className="settings-aside game-sidebar">
                <div className="hud">
                    <div className="hud-title" style={{ borderColor: setup.color }}>{empireName}</div>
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
                                <button className={tool === 'capital' ? 'active' : ''} onClick={() => setTool('capital')}>
                                    Place capital
                                </button>
                            )}
                            <button disabled={!hasCapital} className={tool === 'border' ? 'active' : ''} onClick={() => setTool('border')}>
                                Border
                            </button>
                            <button disabled={!hasCapital} className={tool === 'city' ? 'active' : ''} onClick={() => setTool('city')}>
                                Build city ({cityCost})
                            </button>
                        </div>
                        <p className="hint">
                            {tool === 'capital' && 'Click a land tile to place your capital. It claims the area around it for free.'}
                            {tool === 'border' && 'Drag along your border from one point to another to mark a part of it, then pick its stance under the map. Expansion grows only from Attack parts. Click a part to select it; drag elsewhere to pan.'}
                            {tool === 'city' && 'Click a tile in your territory. Each city adds income every turn.'}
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
                                                {describeOrder(order, width)}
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
                    </>
                )}

                {lastTurn && (
                    <div className="report">
                        <h3>Turn {lastTurn.result.turn - 1} results</h3>
                        {lastTurn.result.events.map((e, i) => 'Income' in e && e.Income.seat === PLAYER_SEAT
                            ? <div key={`e${i}`} className="ok">
                                Income: +{e.Income.amount} gold, +{e.Income.army} army
                                {e.Income.army_lost > 0 && <span className="bad"> ({e.Income.army_lost} lost: army cap)</span>}
                            </div> : null)}
                        {lastTurn.result.reports.filter(r => r.seat === PLAYER_SEAT).map(r => {
                            const status = describeResult(r);
                            return (
                                <div key={r.index}>
                                    <div>{describeOrder(lastTurn.orders[r.index], width)}</div>
                                    <div className={status.ok ? 'ok' : 'bad'}>{status.text}</div>
                                </div>
                            );
                        })}
                    </div>
                )}

                <div className="tile-info">
                    {hover ? `${coords(hover.tile, width)} ${describeTile(hover.info)}` : 'Hover the map for tile info'}
                </div>

                <div className="row">
                    <button className="secondary" onClick={saveGame}>Save</button>
                    <button className="secondary" onClick={loadGame}>Load</button>
                    <button className="secondary" onClick={() => { gameRef.current?.free(); gameRef.current = null; bump(); }}>
                        New game
                    </button>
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
                    memory={memory}
                    revision={revision}
                    empires={info.empires}
                    cities={info.cities}
                    queue={queue}
                    previewTiles={preview.tiles}
                    seat={PLAYER_SEAT}
                    selectingBorder={tool === 'border' && hasCapital && !game.is_over()}
                    borderParts={parts}
                    selectedPartId={selectedPartId}
                    onBorderDrawn={onBorderDrawn}
                    animation={animation}
                    onAnimationDone={() => setAnimation(null)}
                    onTileClick={onTileClick}
                    onTileHover={onTileHover}
                />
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

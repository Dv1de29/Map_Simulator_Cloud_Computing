import { useEffect, useMemo, useRef, useState } from 'react';
import { Game } from 'rust_simulator';

import { useSettingsController, useSettingsSelector } from '../context/Context';
import { fetchMap, formatSettings, hexToColorInt } from '../assets/utils';
import { INITIAL_SETTINGS } from '../assets/initials';
import { SlidersSettings, type SettingsValue, type TerrainKey } from '../types/types';
import Slider from '../components/Slider';
import GameMap, { type MapLayerMode } from './GameMap';
import { coords, describeOrder, describeResult, describeTile } from './describe';
import type {
    CityInfo, EmpireInfo, GameSetup, Order, OrderReport, PreviewResult, RulesInfo, TileInfo, TurnResult,
} from './types';
import '../styles/GameScreen.css';

const PLAYER_SEAT = 0;
const SAVE_KEY = 'mapsim.savedGame';

const MAPS: [string, string][] = [
    ['europe', 'Europe'], ['world', 'World'], ['africa', 'Africa'], ['east_asia', 'East Asia'],
    ['middle_east', 'Middle East'], ['south_america', 'South America'],
    ['west_mediteranean', 'West Mediterranean'], ['scandinavia', 'Scandinavia'],
];
const TERRAINS: TerrainKey[] = ['plain', 'forest', 'river', 'desert', 'water', 'mountain', 'ice'];

type Tool = 'capital' | 'expand' | 'city';

interface SetupForm {
    map: string;
    name: string;
    color: string;
    costs: SettingsValue;
    victoryPercent: number;
    startingTreasury: number;
}

function GameScreen() {
    const isSystemReady = useSettingsSelector(s => s.isSystemReady);
    const controller = useSettingsController();
    const memory = controller.memory;

    const gameRef = useRef<Game | null>(null);
    const [revision, setRevision] = useState(0);
    const [setup, setSetup] = useState<SetupForm>({
        map: 'europe', name: 'My Empire', color: '#E0442B', costs: INITIAL_SETTINGS,
        victoryPercent: 40, startingTreasury: 100,
    });
    const [empireName, setEmpireName] = useState('My Empire');
    const [loading, setLoading] = useState(false);
    const [error, setError] = useState<string | null>(null);

    const [tool, setTool] = useState<Tool>('capital');
    // Budget for the next Expand click; capped by the gold left, so the default means "all of it".
    const [budget, setBudget] = useState(Number.MAX_SAFE_INTEGER);
    const [queue, setQueue] = useState<Order[]>([]);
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
    const cityCost = info?.rules.rules.city_cost ?? 0;
    const reserved = queue.reduce((sum, o) =>
        sum + ('Expand' in o ? o.Expand.budget : 'BuildCity' in o ? cityCost : 0), 0);
    const remaining = Math.max(0, available - reserved);

    // Re-run the preview whenever the queue changes.
    useEffect(() => {
        if (!game || game.is_over()) return;
        try {
            const result = JSON.parse(game.preview(PLAYER_SEAT, JSON.stringify(queue))) as PreviewResult;
            setPreview({ result, tiles: game.preview_claims() });
        } catch (e) {
            console.warn('Preview failed', e);
            setPreview({ result: null, tiles: new Uint32Array() });
        }
    }, [game, queue, revision]);

    // Default tool follows the game phase.
    useEffect(() => {
        setTool(hasCapital ? 'expand' : 'capital');
    }, [hasCapital]);

    useEffect(() => () => gameRef.current?.free(), []);

    const replaceGame = (next: Game) => {
        gameRef.current?.free();
        gameRef.current = next;
        setQueue([]);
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
            const orders = queue;
            const result = JSON.parse(game.play_turn(JSON.stringify([[PLAYER_SEAT, orders]]))) as TurnResult;
            setLastTurn({ result, orders });
            setAnimation(game.claims());
            setQueue([]);
            bump();
        } catch (e) {
            setError(String(e));
        }
    };

    const onTileClick = (tile: number) => {
        if (!game || game.is_over()) return;
        if (tool === 'capital') {
            setQueue(q => [...q.filter(o => !('PlaceCapital' in o)), { PlaceCapital: { tile } }]);
        } else if (tool === 'expand') {
            const amount = Math.min(budget, remaining);
            if (amount <= 0) return setError('No gold left this turn for another expansion.');
            setQueue(q => [...q, { Expand: { target: tile, budget: amount } }]);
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
                            <button disabled={!hasCapital} className={tool === 'expand' ? 'active' : ''} onClick={() => setTool('expand')}>
                                Expand
                            </button>
                            <button disabled={!hasCapital} className={tool === 'city' ? 'active' : ''} onClick={() => setTool('city')}>
                                Build city ({cityCost})
                            </button>
                        </div>
                        <p className="hint">
                            {tool === 'capital' && 'Click a land tile to place your capital. It claims the area around it for free.'}
                            {tool === 'expand' && 'Click where to grow toward. The cheapest path is claimed first, then the area around it.'}
                            {tool === 'city' && 'Click a tile in your territory. Each city adds income every turn.'}
                        </p>
                        {tool === 'expand' && (
                            <div className="sliders">
                                <Slider label="Budget per expansion" value={Math.min(budget, Math.max(remaining, 1))}
                                    min={1} max={Math.max(remaining, 1)} onChange={setBudget} />
                            </div>
                        )}
                        <div className="gold-line">
                            Available this turn: <b>{available}</b> · queued: <b>{reserved}</b> · left: <b>{remaining}</b>
                        </div>

                        <ul className="queue">
                            {queue.length === 0 && <li className="empty">No orders queued.</li>}
                            {queue.map((order, i) => {
                                const report = previewReports.get(i);
                                const status = report ? describeResult(report) : null;
                                return (
                                    <li key={i}>
                                        <div>
                                            <div>{describeOrder(order, width)}</div>
                                            {status && <div className={status.ok ? 'ok' : 'bad'}>{status.text}</div>}
                                        </div>
                                        <button onClick={() => setQueue(q => q.filter((_, j) => j !== i))}>✕</button>
                                    </li>
                                );
                            })}
                        </ul>
                        <button className="primary" disabled={animation !== null} onClick={playTurn}>
                            Play turn {queue.length === 0 ? '(pass)' : ''}
                        </button>
                    </>
                )}

                {lastTurn && (
                    <div className="report">
                        <h3>Turn {lastTurn.result.turn - 1} results</h3>
                        {lastTurn.result.events.map((e, i) => 'Income' in e && e.Income.seat === PLAYER_SEAT
                            ? <div key={`e${i}`} className="ok">Income: +{e.Income.amount} gold</div> : null)}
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
                    animation={animation}
                    onAnimationDone={() => setAnimation(null)}
                    onTileClick={onTileClick}
                    onTileHover={onTileHover}
                />
            </aside>
        </div>
    );
}

export default GameScreen;

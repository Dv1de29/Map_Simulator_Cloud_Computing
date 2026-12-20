/**
 * The setup screen: pick a map, create empires (like the Map tab, without growing), place their
 * capitals on the map, choose which one you play, and start.
 */
import { useMemo, useState } from 'react';
import type { Game } from 'rust_simulator';
import Slider from '../../components/Slider';
import { SlidersSettings, type TerrainKey } from '../../types/types';
import GameMap from '../GameMap';
import { coords, describeRejection, describeTile } from '../describe';
import type { CityInfo, EmpireInfo, TileInfo } from '../types';
import {
    buildSetupGame, MAPS, MAX_EMPIRES, MAX_START_TILES, newDraft, type DraftEmpire, type SetupForm,
} from './drafts';
import { fromPreset, PRESET_FILE_EXTENSION, toPreset } from './preset';
import { parseGrid, randomCapitals } from './randomEmpires';
import { downloadFile, fileSafe, pickTextFile } from '../io/files';
import { useSetupPreview } from './useSetupPreview';

const TERRAINS: TerrainKey[] = ['plain', 'forest', 'river', 'desert', 'water', 'mountain', 'ice'];

export interface StartedGame {
    game: Game;
    names: string[];
    playerSeat: number;
}

interface SetupScreenProps {
    form: SetupForm;
    setForm: (update: (f: SetupForm) => SetupForm) => void;
    memory: WebAssembly.Memory;
    onStart: (started: StartedGame) => void;
    onLoad: () => void;
    /** Load a game from a save file. */
    onImportSave: () => void;
    loadError: string | null;
}

const NO_TILES = new Uint32Array();

function SetupScreen({ form, setForm, memory, onStart, onLoad, onImportSave, loadError }: SetupScreenProps) {
    const { drafts, activeId, playerId, rules } = form;
    const preview = useSetupPreview(form.map, drafts, rules, form.seed);
    const [hover, setHover] = useState<{ tile: number; info: TileInfo } | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [randomCount, setRandomCount] = useState(5);
    const grid = useMemo(() => (preview.mapText ? parseGrid(preview.mapText) : null), [preview.mapText]);

    const active = drafts.find(d => d.id === activeId) ?? drafts[0];
    const seatOf = (id: number) => drafts.findIndex(d => d.id === id);

    const info = useMemo(() => {
        if (!preview.game) return null;
        return {
            empires: JSON.parse(preview.game.empires_json()) as EmpireInfo[],
            cities: JSON.parse(preview.game.cities_json()) as CityInfo[],
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [preview.game, preview.revision]);

    const updateDraft = (id: number, change: Partial<DraftEmpire>) =>
        setForm(f => ({ ...f, drafts: f.drafts.map(d => (d.id === id ? { ...d, ...change } : d)) }));

    const addEmpire = () => setForm(f => {
        if (f.drafts.length >= MAX_EMPIRES) return f;
        const draft = newDraft(f.nextId, f.drafts.length);
        return { ...f, drafts: [...f.drafts, draft], activeId: draft.id, nextId: f.nextId + 1 };
    });

    // Adds bot empires with random capitals, spread out from each other and from existing ones.
    const addRandomEmpires = () => {
        if (!grid) return;
        const room = MAX_EMPIRES - drafts.length;
        const capitals = randomCapitals(grid, drafts.flatMap(d => (d.capital === null ? [] : [d.capital])),
            Math.min(randomCount, room));
        if (capitals.length < Math.min(randomCount, room)) {
            setError(`Only found room for ${capitals.length} more capital(s) on this map.`);
        } else {
            setError(null);
        }
        setForm(f => {
            const added = capitals.map((capital, i) => ({ ...newDraft(f.nextId + i, f.drafts.length + i), capital }));
            return { ...f, drafts: [...f.drafts, ...added], nextId: f.nextId + added.length };
        });
    };

    const deleteEmpire = (id: number) => setForm(f => {
        if (f.drafts.length === 1) return f;
        const remaining = f.drafts.filter(d => d.id !== id);
        return {
            ...f,
            drafts: remaining,
            activeId: f.activeId === id ? remaining[0].id : f.activeId,
            playerId: f.playerId === id ? remaining[0].id : f.playerId,
        };
    });

    const onTileClick = (tile: number) => {
        if (!preview.game) return;
        const tileInfo = JSON.parse(preview.game.tile_json(tile)) as TileInfo;
        if (tileInfo.terrain === 'W' || tileInfo.terrain === 'U') {
            return setError("A capital can't be placed on water.");
        }
        const other = drafts.find(d => d.id !== active.id && d.capital === tile);
        if (other) return setError(`${other.name} already has its capital there.`);
        updateDraft(active.id, { capital: tile });
        setError(null);
    };

    const onTileHover = (tile: number | null) => {
        if (!preview.game || tile === null) return setHover(null);
        setHover({ tile, info: JSON.parse(preview.game.tile_json(tile)) as TileInfo });
    };

    // Empires without a capital place it in the first turn: yours by you, the others by their bot.
    const unplacedBots = drafts.filter(d => d.capital === null && d.id !== playerId);
    const rejectedNames = preview.rejected.map(r => `${drafts[r.seat]?.name ?? `Empire ${r.seat + 1}`}: ${
        'Err' in r.result ? describeRejection(r.result.Err) : ''}`);
    const canStart = preview.mapText !== null && preview.rejected.length === 0;

    const start = () => {
        if (!preview.mapText) return;
        try {
            // A fresh game from the same inputs (the preview game belongs to the preview).
            const { game, rejected } = buildSetupGame(preview.mapText, drafts, rules, form.seed);
            if (rejected.length > 0) {
                game.free();
                return setError('Some capitals were rejected; move them first.');
            }
            onStart({ game, names: drafts.map(d => d.name || 'Empire'), playerSeat: seatOf(playerId) });
            // The next game gets a new seed.
            setForm(f => ({ ...f, seed: Math.floor(Math.random() * 2 ** 31) }));
        } catch (e) {
            setError(String(e));
        }
    };

    const exportPreset = () => {
        if (!preview.game) return;
        const preset = toPreset(form, preview.game.width(), preview.game.height());
        downloadFile(`${fileSafe(form.map)}${PRESET_FILE_EXTENSION}`, JSON.stringify(preset, null, 2));
    };

    const importPreset = async () => {
        const text = await pickTextFile('.json,application/json');
        if (text === null) return;
        try {
            const next = await fromPreset(text, form);
            setForm(() => next);
            setError(null);
        } catch (e) {
            setError(`Couldn't import preset: ${e instanceof Error ? e.message : e}`);
        }
    };

    const width = preview.game?.width() ?? 1;

    return (
        <div className="game-page play-page">
            <aside className="settings-aside game-sidebar">
                <h2>New game</h2>
                <label className="field">
                    <span>Map</span>
                    <select value={form.map} onChange={e => {
                        const map = e.target.value;
                        // Capitals belong to a map: clear them when it changes.
                        setForm(f => ({ ...f, map, drafts: f.drafts.map(d => ({ ...d, capital: null })) }));
                    }}>
                        {MAPS.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
                    </select>
                </label>

                <h3>Empires</h3>
                <ul className="draft-list">
                    {drafts.map(d => (
                        <li key={d.id} className={d.id === active.id ? 'active' : ''} onClick={() => setForm(f => ({ ...f, activeId: d.id }))}>
                            <i className="swatch" style={{ background: d.color }} />
                            <span className="draft-name">{d.name || 'Empire'}</span>
                            {d.id === playerId && <span className="badge">You</span>}
                            <span className={d.capital === null ? 'draft-cap missing' : 'draft-cap'}>
                                {d.capital === null ? 'no capital' : coords(d.capital, width)}
                            </span>
                        </li>
                    ))}
                </ul>
                <div className="row">
                    <button className="secondary" disabled={drafts.length >= MAX_EMPIRES} onClick={addEmpire}>Add empire</button>
                    <button className="secondary" disabled={drafts.length === 1} onClick={() => deleteEmpire(active.id)}>Delete</button>
                </div>
                <div className="sliders">
                    <Slider label="Random bot empires" value={randomCount} min={1} max={25} onChange={setRandomCount} />
                </div>
                <button className="secondary" disabled={!grid || drafts.length >= MAX_EMPIRES} onClick={addRandomEmpires}>
                    Add {randomCount} random empire{randomCount === 1 ? '' : 's'}
                </button>
                <label className="field">
                    <span>Play as</span>
                    <select value={playerId} onChange={e => setForm(f => ({ ...f, playerId: Number(e.target.value) }))}>
                        {drafts.map(d => <option key={d.id} value={d.id}>{d.name || 'Empire'}</option>)}
                    </select>
                </label>

                <h3>Edit: {active.name || 'Empire'}</h3>
                <label className="field">
                    <span>Name</span>
                    <input value={active.name} onChange={e => updateDraft(active.id, { name: e.target.value })} />
                </label>
                <label className="field">
                    <span>Colour</span>
                    <input type="color" value={active.color} onChange={e => updateDraft(active.id, { color: e.target.value })} />
                </label>
                <div className="row">
                    <span className="hint">
                        {active.capital === null
                            ? 'Click a land tile to place this empire\'s capital (or leave it to the bot / your first turn).'
                            : `Capital at ${coords(active.capital, width)}. Click the map to move it.`}
                    </span>
                    {active.capital !== null && (
                        <button className="secondary" onClick={() => updateDraft(active.id, { capital: null })}>Clear</button>
                    )}
                </div>
                <div className="sliders">
                    <Slider label="Starting tiles" value={active.startTiles} min={1} max={MAX_START_TILES} step={1}
                        onChange={v => updateDraft(active.id, { startTiles: v })} />
                </div>
                <p className="hint">Land the empire starts with around its capital (capital included), cheapest terrain first.</p>
                <p className="hint">Terrain costs: gold to expand onto each terrain. Fixed for the whole game.</p>
                <div className="sliders">
                    {TERRAINS.map(key => (
                        <Slider key={key} label={SlidersSettings[key].label} value={active.costs[key]}
                            min={SlidersSettings[key].min} max={SlidersSettings[key].max}
                            onChange={v => updateDraft(active.id, { costs: { ...active.costs, [key]: v } })} />
                    ))}
                </div>

                <h3>Game settings</h3>
                <div className="sliders">
                    <Slider label="Victory: % of land" value={rules.victoryPercent} min={1} max={100}
                        onChange={v => setForm(f => ({ ...f, rules: { ...f.rules, victoryPercent: v } }))} />
                    <Slider label="Starting gold" value={rules.startingTreasury} min={0} max={5000} step={50}
                        onChange={v => setForm(f => ({ ...f, rules: { ...f.rules, startingTreasury: v } }))} />
                    <Slider label="Starting army" value={rules.startingArmy} min={0} max={1000} step={10}
                        onChange={v => setForm(f => ({ ...f, rules: { ...f.rules, startingArmy: v } }))} />
                </div>
                <p className="hint">Every empire you don't play is a bot: it places its capital if needed, expands and builds cities with some randomness.</p>

                {unplacedBots.length > 0 && (
                    <p className="hint">Their bots will choose a capital: {unplacedBots.map(d => d.name || 'Empire').join(', ')}</p>
                )}
                {rejectedNames.length > 0 && <p className="error">Capital rejected · {rejectedNames.join(' · ')}</p>}
                <button className="primary" disabled={!canStart} onClick={start}>Start game</button>
                <div className="row">
                    <button className="secondary" disabled={!preview.game} onClick={exportPreset}>Export preset</button>
                    <button className="secondary" onClick={importPreset}>Import preset</button>
                </div>
                <div className="row">
                    <button className="secondary" onClick={onLoad}>Load saved game</button>
                    <button className="secondary" onClick={() => { setError(null); onImportSave(); }}>Import save</button>
                </div>
                {[error, preview.error, loadError].filter(Boolean).map(message => (
                    <p key={message} className="error">{message}</p>
                ))}
                <div className="tile-info">
                    {hover ? `${coords(hover.tile, width)} ${describeTile(hover.info, drafts.map(d => d.name))}` : 'Hover the map for tile info'}
                </div>
            </aside>
            <aside className="map-aside">
                {preview.game && info ? (
                    <GameMap
                        game={preview.game}
                        layer="territory"
                        memory={memory}
                        revision={preview.revision}
                        empires={info.empires}
                        cities={info.cities}
                        queue={[]}
                        previewTiles={NO_TILES}
                        seat={Math.max(0, seatOf(active.id))}
                        selectingBorder={false}
                        borderParts={[]}
                        selectedPartId={null}
                        onBorderDrawn={() => {}}
                        animation={null}
                        onAnimationDone={() => {}}
                        onTileClick={onTileClick}
                        onTileHover={onTileHover}
                    />
                ) : (
                    <div className="game-placeholder"><p>Loading map…</p></div>
                )}
            </aside>
        </div>
    );
}

export default SetupScreen;

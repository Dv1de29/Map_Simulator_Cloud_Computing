// Human-readable text for orders, results and tiles.
import type { GameEvent, Order, OrderReport, Rejection, TileInfo } from './types';
import { get_activeInfo_resource, get_activeInfo_terrain } from '../types/types';

export const coords = (tile: number, width: number) => `(${tile % width}, ${Math.floor(tile / width)})`;

/** Name of the empire in `seat`: `names[seat]`, else "Empire N". */
export const empireName = (seat: number, names?: string[]) => names?.[seat] || `Empire ${seat + 1}`;

export function describeOrder(order: Order, width: number, names?: string[]): string {
    if ('PlaceCapital' in order) return `Place capital at ${coords(order.PlaceCapital.tile, width)}`;
    if ('SetBorder' in order) return `${order.SetBorder.stance} border (${order.SetBorder.tiles.length} tiles)`;
    if ('Expand' in order) return `Expand from Attack borders, up to ${order.Expand.budget} gold`;
    if ('BuildCity' in order) return `Build city at ${coords(order.BuildCity.tile, width)}`;
    if ('DeclareWar' in order) return `Declare war on ${empireName(order.DeclareWar.target, names)}`;
    if ('ProposeAlliance' in order) return `Propose alliance to ${empireName(order.ProposeAlliance.target, names)}`;
    if ('ProposePeace' in order) return `Propose peace to ${empireName(order.ProposePeace.target, names)}`;
    return `${order.RespondProposal.accept ? 'Accept' : 'Reject'} proposal #${order.RespondProposal.proposal}`;
}

const REJECTION_TEXT: Record<string, string> = {
    OutOfBounds: 'outside the map',
    NotLiveable: "can't be owned (water)",
    NotYourTile: 'not your territory',
    CityExists: 'there is already a city there',
    NoCapital: 'place your capital first',
    AlreadyHasCapital: 'you already have a capital',
    NotEnoughGold: 'not enough gold',
    NoArmy: 'no army to expand with',
    ZeroBudget: 'budget is zero',
    BadBorderSize: 'border part is empty or too long',
    NoAttackBorder: 'no Attack border part this turn',
    DuplicateExpand: 'only one expansion per turn',
    TooManyOrders: 'too many orders this turn',
    Eliminated: 'your empire was eliminated',
    InvalidTarget: 'not a valid empire',
    AlreadyAtWar: 'already at war (or war already declared)',
    NotAtWar: 'not at war with them',
    Allied: 'you are allies',
    AlreadyProposed: 'a proposal between you is already open',
    AllianceFull: 'the alliance would be too large',
    ProposalNotFound: 'no such open proposal (it may have expired)',
};

export function describeRejection(r: Rejection): string {
    if (typeof r === 'string') return REJECTION_TEXT[r] ?? r;
    if ('NotBorderTile' in r) return `tile ${r.NotBorderTile.tile} is not on your border`;
    if ('InTruce' in r) return `truce until turn ${r.InTruce.until}`;
    return `tile owned by empire ${r.TileOwned.owner + 1}`;
}

export function describeResult(report: OrderReport): { ok: boolean; text: string } {
    const result = report.result;
    if ('Err' in result) return { ok: false, text: `Rejected: ${describeRejection(result.Err)}` };
    const effect = result.Ok;
    if ('CapitalPlaced' in effect) return { ok: true, text: 'Capital founded' };
    if ('CityBuilt' in effect) return { ok: true, text: `City built for ${effect.CityBuilt.gold_spent} gold` };
    if ('BorderSet' in effect) {
        const { stance, tiles } = effect.BorderSet;
        return { ok: true, text: stance === 'Attack' ? `${tiles} tiles to attack from` : `${tiles} tiles held (harder to capture)` };
    }
    if ('WarDeclared' in effect) return { ok: true, text: 'War declared: fighting starts next turn' };
    if ('ProposalSent' in effect) return { ok: true, text: 'Proposal sent' };
    if ('ProposalAnswered' in effect) {
        return { ok: true, text: effect.ProposalAnswered.accepted ? 'Accepted: takes effect next turn' : 'Rejected' };
    }
    const e = effect.Expanded;
    const captured = e.tiles_captured > 0 ? ` (${e.tiles_captured} captured from enemies)` : '';
    return { ok: true, text: `Claimed ${e.tiles_claimed} tiles${captured} for ${e.gold_spent} of ${e.budget} gold and ${e.army_spent} army` };
}

/** Text for a turn event that matters to `seat`, or null to leave it out of the report. */
export function describeEvent(e: GameEvent, seat: number, names?: string[]): { ok: boolean; text: string } | null {
    const n = (s: number) => (s === seat ? 'you' : empireName(s, names));
    const involves = (...seats: number[]) => seats.includes(seat);
    if ('Income' in e) {
        if (e.Income.seat !== seat) return null;
        const lost = e.Income.army_lost > 0 ? ` (${e.Income.army_lost} lost: army cap)` : '';
        return { ok: true, text: `Income: +${e.Income.amount} gold, +${e.Income.army} army${lost}` };
    }
    if ('WarDeclared' in e) return { ok: !involves(e.WarDeclared.target), text: `${n(e.WarDeclared.by)} declared war on ${n(e.WarDeclared.target)}` };
    if ('WarStarted' in e) return { ok: !involves(e.WarStarted.a, e.WarStarted.b), text: `War began: ${n(e.WarStarted.a)} vs ${n(e.WarStarted.b)}` };
    if ('PeaceMade' in e) return { ok: true, text: `Peace: ${n(e.PeaceMade.a)} and ${n(e.PeaceMade.b)}` };
    if ('AllianceFormed' in e) return { ok: true, text: `Alliance: ${n(e.AllianceFormed.a)} and ${n(e.AllianceFormed.b)}` };
    if ('CityCaptured' in e) {
        const { seat: by, from } = e.CityCaptured;
        return involves(by, from) ? { ok: by === seat, text: `${n(by)} captured a city from ${n(from)}` } : null;
    }
    if ('CapitalMoved' in e) return { ok: e.CapitalMoved.seat !== seat, text: `${n(e.CapitalMoved.seat)} lost the capital; it moved to another city` };
    if ('Eliminated' in e) return { ok: e.Eliminated.seat !== seat, text: `${n(e.Eliminated.seat)} ${e.Eliminated.seat === seat ? 'were' : 'was'} eliminated` };
    if ('ProposalMade' in e) {
        const p = e.ProposalMade;
        return involves(p.to) ? { ok: true, text: `${n(p.from)} proposed ${p.kind === 'Peace' ? 'peace' : 'an alliance'}` } : null;
    }
    if ('ProposalAnswered' in e) {
        const p = e.ProposalAnswered;
        if (!involves(p.from)) return null;
        return { ok: p.accepted, text: `${n(p.to)} ${p.accepted ? 'accepted' : 'rejected'} your ${p.kind === 'Peace' ? 'peace' : 'alliance'} proposal` };
    }
    if ('ProposalExpired' in e) {
        const p = e.ProposalExpired;
        return involves(p.from, p.to) ? { ok: false, text: `A ${p.kind === 'Peace' ? 'peace' : 'alliance'} proposal between ${n(p.from)} and ${n(p.to)} expired` } : null;
    }
    return null;
}

/** `names[seat]`, when given, names the owner instead of "empire N". */
export function describeTile(tile: TileInfo, names?: string[]): string {
    const terrain = get_activeInfo_terrain(tile.terrain).name;
    const resource = tile.resource !== '.' && tile.resourceValue > 0
        ? `, ${get_activeInfo_resource(tile.resource).name} (${tile.resourceValue})` : '';
    const owner = tile.owner === null ? 'neutral' : (names?.[tile.owner] || `empire ${tile.owner + 1}`);
    const city = tile.city !== null ? ', city' : '';
    const control = tile.owner !== null ? `, control ${tile.control}` : '';
    return `${terrain}${resource}: ${owner}${city}${control}`;
}

/** 0xAABBGGRR (pixel-buffer colour) → "#RRGGBB". */
export function colorIntToHex(c: number): string {
    const r = c & 0xff, g = (c >> 8) & 0xff, b = (c >> 16) & 0xff;
    return '#' + [r, g, b].map(v => v.toString(16).padStart(2, '0')).join('');
}

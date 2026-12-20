/** What the player may do diplomatically towards one empire, from `DiplomacyInfo`. */
import type { DiplomacyInfo, Order } from '../types';

export type DiplomacyAction = 'DeclareWar' | 'ProposeAlliance' | 'ProposePeace';

export interface ActionOption {
    action: DiplomacyAction;
    label: string;
    /** Why it can't be chosen now, or null when it can. */
    blocked: string | null;
}

export const actionOrder = (action: DiplomacyAction, target: number): Order =>
    ({ [action]: { target } }) as Order;

/** The diplomacy order in `queue` aimed at `target`, if any. */
export function queuedAction(queue: Order[], target: number): DiplomacyAction | null {
    for (const o of queue) {
        if ('DeclareWar' in o && o.DeclareWar.target === target) return 'DeclareWar';
        if ('ProposeAlliance' in o && o.ProposeAlliance.target === target) return 'ProposeAlliance';
        if ('ProposePeace' in o && o.ProposePeace.target === target) return 'ProposePeace';
    }
    return null;
}

/** Status line and the actions available towards `target`. */
export function optionsFor(d: DiplomacyInfo, me: number, target: number): { status: string; options: ActionOption[] } {
    const rel = d.relations.find(r => r.seat === target);
    if (!rel || rel.eliminated) return { status: 'Eliminated', options: [] };
    const warPending = d.pending.some(c => 'War' in c && [c.War.by, c.War.target].includes(target));
    const peacePending = d.pending.some(c => 'Peace' in c && [c.Peace.a, c.Peace.b].includes(target));
    const alliancePending = d.pending.some(c => 'Alliance' in c && [c.Alliance.a, c.Alliance.b].includes(target));
    const openProposal = d.proposals.find(p => (p.from === me && p.to === target) || (p.from === target && p.to === me));
    const proposalBlock = openProposal
        ? (openProposal.from === me ? 'You already sent them a proposal' : 'They sent you a proposal: answer it in the sidebar')
        : null;

    if (rel.relation === 'alliance') return { status: 'Allied', options: [] };
    if (rel.relation === 'war') {
        return {
            status: peacePending ? `At war (since turn ${rel.warSince}) · peace next turn` : `At war since turn ${rel.warSince}`,
            options: [{ action: 'ProposePeace', label: 'Propose peace', blocked: peacePending ? 'Peace starts next turn' : proposalBlock }],
        };
    }
    const truce = rel.truceUntil !== null ? `Truce until turn ${rel.truceUntil}` : null;
    const full = d.alliance.length >= d.maxAllianceSize ? `Alliance is full (max ${d.maxAllianceSize})` : null;
    return {
        status: warPending ? 'War declared: starts next turn' : alliancePending ? 'Alliance starts next turn' : truce ?? 'At peace',
        options: [
            { action: 'DeclareWar', label: 'Declare war', blocked: warPending ? 'War already declared' : truce },
            { action: 'ProposeAlliance', label: 'Propose alliance', blocked: warPending ? 'War declared' : alliancePending ? 'Alliance starts next turn' : full ?? proposalBlock },
        ],
    };
}

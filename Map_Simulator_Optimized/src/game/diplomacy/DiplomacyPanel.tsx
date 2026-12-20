import { colorIntToHex, empireName } from '../describe';
import type { DiplomacyInfo, EmpireInfo, Order } from '../types';

interface DiplomacyPanelProps {
    me: number;
    names: string[];
    empires: EmpireInfo[];
    diplomacy: DiplomacyInfo;
    queue: Order[];
    /** Queue an answer to a proposal (replacing an earlier answer to the same proposal). */
    onRespond: (proposal: number, accept: boolean) => void;
}

const RELATION_LABEL = { peace: 'Peace', war: 'War', alliance: 'Ally' } as const;

/** Sidebar section: incoming proposals to answer, and relations that aren't plain peace. */
export function DiplomacyPanel({ me, names, empires, diplomacy, queue, onRespond }: DiplomacyPanelProps) {
    const answer = (id: number) => {
        for (const o of queue) if ('RespondProposal' in o && o.RespondProposal.proposal === id) return o.RespondProposal.accept;
        return null;
    };
    // Proposals made this turn can only be answered from the next one.
    const incoming = diplomacy.proposals.filter(p => p.to === me && p.turn < diplomacy.turn);
    const notable = diplomacy.relations.filter(r => !r.eliminated && (r.relation !== 'peace' || r.truceUntil !== null));
    const swatch = (seat: number) => <i className="swatch" style={{ background: colorIntToHex(empires[seat]?.color ?? 0) }} />;

    return (
        <div className="diplomacy-panel">
            <h3>Diplomacy</h3>
            {incoming.map(p => {
                const a = answer(p.id);
                return (
                    <div key={p.id} className="proposal">
                        <div>{swatch(p.from)}{empireName(p.from, names)} proposes {p.kind === 'Peace' ? 'peace' : 'an alliance'}</div>
                        <div className="row">
                            <button className={a === true ? 'active' : ''} onClick={() => onRespond(p.id, true)}>Accept</button>
                            <button className={a === false ? 'active' : ''} onClick={() => onRespond(p.id, false)}>Reject</button>
                        </div>
                    </div>
                );
            })}
            {notable.length === 0 && incoming.length === 0
                ? <p className="hint">At peace with everyone. Right-click another empire on the map to declare war or propose an alliance.</p>
                : (
                    <ul className="relations">
                        {notable.map(r => (
                            <li key={r.seat} className={r.relation}>
                                {swatch(r.seat)}{empireName(r.seat, names)}
                                <span>{r.relation === 'peace' ? `Truce until ${r.truceUntil}` : RELATION_LABEL[r.relation]}</span>
                            </li>
                        ))}
                    </ul>
                )}
        </div>
    );
}

import { useEffect, useRef } from 'react';
import { colorIntToHex, empireName } from '../describe';
import type { DiplomacyInfo, EmpireInfo, Order } from '../types';
import { optionsFor, queuedAction, type DiplomacyAction } from './diplomacyOrders';

interface DiplomacyMenuProps {
    /** Screen position of the right-click. */
    x: number;
    y: number;
    target: EmpireInfo;
    me: number;
    names: string[];
    diplomacy: DiplomacyInfo;
    queue: Order[];
    /** Queue the action, or remove it if it's already queued. */
    onToggle: (action: DiplomacyAction) => void;
    onClose: () => void;
}

/** Small menu at the cursor for diplomacy with one empire. Closes on outside click or Escape. */
export function DiplomacyMenu({ x, y, target, me, names, diplomacy, queue, onToggle, onClose }: DiplomacyMenuProps) {
    const ref = useRef<HTMLDivElement>(null);
    useEffect(() => {
        const down = (e: PointerEvent) => { if (!ref.current?.contains(e.target as Node)) onClose(); };
        const key = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose(); };
        window.addEventListener('pointerdown', down, true);
        window.addEventListener('keydown', key);
        return () => { window.removeEventListener('pointerdown', down, true); window.removeEventListener('keydown', key); };
    }, [onClose]);

    const { status, options } = optionsFor(diplomacy, me, target.seat);
    const queued = queuedAction(queue, target.seat);
    // Keep the menu on screen.
    const left = Math.min(x, window.innerWidth - 240);
    const top = Math.min(y, window.innerHeight - 200);

    return (
        <div className="diplomacy-menu" ref={ref} style={{ left, top }} role="menu"
            onContextMenu={e => e.preventDefault()}>
            <div className="diplomacy-menu-title">
                <i className="swatch" style={{ background: colorIntToHex(target.color) }} />
                {empireName(target.seat, names)}
            </div>
            <div className="diplomacy-menu-status">{status}</div>
            {options.map(o => {
                const isQueued = queued === o.action;
                return (
                    <button key={o.action} role="menuitem"
                        className={`${o.action === 'DeclareWar' ? 'danger' : ''} ${isQueued ? 'queued' : ''}`}
                        disabled={!isQueued && (o.blocked !== null || queued !== null)}
                        title={o.blocked ?? undefined}
                        onClick={() => { onToggle(o.action); onClose(); }}>
                        {isQueued ? `✓ ${o.label} (queued: click to cancel)` : o.label}
                        {!isQueued && o.blocked && <small>{o.blocked}</small>}
                    </button>
                );
            })}
            {options.length === 0 && <div className="diplomacy-menu-empty">No actions available</div>}
        </div>
    );
}

/* The notification bell of the TopBar (task U1, flows.md §2): badge with the unread count, and a panel
   whose mascot header sums the state up (sleep → work → error → success → idle, in that priority),
   tabs all/unread/err, Read all, Clear. A row is coloured by its tone with its mini Aries Neko; a click
   marks it read and opens its page. Closes on a click outside #bell-wrap or on Esc. */
import { tx } from '../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import Mascot from '../components/Mascot.jsx';
import { POSE } from '../components/Toast.jsx';
import { Button } from '../components/ui.jsx';
import { I, Icon } from './Icon.jsx';

const TABS = [['all', () => tx('ALL')], ['unread', () => tx('NOTIF_TAB_UNREAD')], ['err', () => tx('ERROR_2')]];

export default function NotificationBell({ items, running, onRead, onReadAll, onClear, onNavigate }) {
  const [open, setOpen] = useState(false), [filter, setFilter] = useState('all');
  const here = useRef(null);
  useEffect(() => {
    if (!open) return;
    const out = e => { if (!here.current.contains(e.target)) setOpen(false); };
    const key = e => { if (e.key === 'Escape' && !e.isComposing) setOpen(false); };
    document.addEventListener('mousedown', out);
    document.addEventListener('keydown', key);
    return () => { document.removeEventListener('mousedown', out); document.removeEventListener('keydown', key); };
  }, [open]);
  const unread = items.filter(n => n.unread), unreadErr = unread.filter(n => n.tone === 'err');
  const head = !items.length ? { pose: 'sleep', title: tx('NOTIF_NONE'), sub: tx('NOTIF_NONE_SUB') }
    : running ? { pose: 'working', title: tx('NOTIF_RUNNING'), sub: tx('NOTIF_RUNNING_SUB', unread.length) }
      : unreadErr.length ? { pose: 'error', title: tx('NOTIF_ERR_N', unreadErr.length), sub: tx('NOTIF_ERR_SUB') }
        : unread.length ? { pose: 'success', title: tx('NOTIF_UNREAD_N', unread.length), sub: tx('NOTIF_UNREAD_SUB') }
          : { pose: 'idle', title: tx('NOTIF_OK'), sub: tx('NOTIF_OK_SUB') };
  const list = items.filter(n => filter === 'all' || (filter === 'unread' ? n.unread : n.tone === 'err'));
  const pick = n => { onRead(n.id); if (n.page) onNavigate(n.page); setOpen(false); };
  return <div className="bell-wrap" id="bell-wrap" ref={here}>
    <button type="button" className="icb" id="btn-bell" aria-haspopup="dialog" aria-expanded={open} aria-controls={open ? 'notif-panel' : undefined}
      aria-label={tx('NOTIF_BELL')} title={unread.length ? tx('NOTIF_UNREAD_N', unread.length) : tx('NOTIF_BELL')} onClick={() => setOpen(o => !o)}>
      <Icon d={I.bell} />{unread.length > 0 && <span className="bell-badge">{unread.length > 99 ? '99+' : unread.length}</span>}
    </button>
    {open && <section className="notif-panel" id="notif-panel" role="dialog" aria-label={tx('NOTIF_PANEL')}>
      <div className="notif-mascot-head">
        <Mascot motion={head.pose} size={50} />
        <div className="notif-head-info"><div className="notif-head-title">{head.title}</div><div className="notif-head-sub">{head.sub}</div></div>
      </div>
      <div className="notif-bar">
        {TABS.map(([f, label]) => <button type="button" key={f} className={'notif-tab' + (filter === f ? ' on' : '')} aria-pressed={filter === f} onClick={() => setFilter(f)}>{label()}</button>)}
        <span style={{ flex: 1 }} />
        <Button size="sm" id="notif-read-all" onClick={onReadAll} disabled={!unread.length}>{tx('NOTIF_READ_ALL')}</Button>
        <Button size="sm" variant="danger" id="notif-clear" onClick={onClear} disabled={!items.length}>{tx('DELETE')}</Button>
      </div>
      <div className="notif-list">
        {!list.length && <div className="notif-empty"><Mascot motion="sleep" size={46} /><span className="hint">{tx('NOTIF_EMPTY')}</span></div>}
        {list.map(n => <button type="button" key={n.id} className={'notif-item tone-' + n.tone + (n.unread ? ' unread' : '')} onClick={() => pick(n)}>
          <Mascot motion={POSE[n.tone] || 'idle'} size={34} />
          <span className="notif-item-body">
            <span className="notif-row-top"><span className="notif-title">{n.title}</span><span className="notif-time">{n.time}</span></span>
            {n.detail && <span className="notif-detail">{n.detail}</span>}
          </span>
        </button>)}
      </div>
    </section>}
  </div>;
}

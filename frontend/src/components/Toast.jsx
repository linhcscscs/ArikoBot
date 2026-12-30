/* The dual notification system (task U1, flows.md §2): one module-level store feeds both this
   ToastStack (bottom-right, transient, at most 4 for ~4.5s) and the bell's list
   (shell/NotificationBell.jsx, at most 25). Any code calls pushNotice({ tone, title, detail, page });
   every row carries its tone colour and the matching mini Aries Neko (no innerHTML, no click blocking). */
import { tx } from '../i18n/core.js';
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import Mascot from './Mascot.jsx';
import { I, Icon } from '../shell/Icon.jsx';

export const MAX_NOTICES = 25, MAX_TOASTS = 4, TOAST_MS = 4500;
/* the mascot reaction of a tone (flows.md §2): ok → success, warn → work(ing), err → error, info → idle */
export const POSE = { ok: 'success', warn: 'working', err: 'error', info: 'idle' };

let items = [], seq = 0;
const listeners = new Set();
const emit = () => listeners.forEach(f => f());
const subscribe = f => { listeners.add(f); return () => listeners.delete(f); };
const snapshot = () => items;

const hhmm = d => String(d.getHours()).padStart(2, '0') + ':' + String(d.getMinutes()).padStart(2, '0');

export function pushNotice({ tone = 'info', title, detail = '', page = '' }) {
  const n = { id: ++seq, tone, title: String(title ?? ''), detail: String(detail ?? ''), page, time: hhmm(new Date()), unread: true };
  items = [n, ...items].slice(0, MAX_NOTICES);
  emit();
  return n;
}
export const useNotifications = () => useSyncExternalStore(subscribe, snapshot);
export const useToast = () => useCallback(pushNotice, []);
export function markRead(id) { items = items.map(n => n.id === id ? { ...n, unread: false } : n); emit(); }
export function markAllRead() { items = items.map(n => n.unread ? { ...n, unread: false } : n); emit(); }
export function clearNotifications() { items = []; emit(); }

/* one toast: its own 4.5s timer, a hand close, the tone colour from .toast.ok/.warn/.err/.info */
function Toast({ n, onClose }) {
  useEffect(() => { const t = setTimeout(() => onClose(n.id), TOAST_MS); return () => clearTimeout(t); }, [n.id, onClose]);
  return <div className={'toast ' + n.tone}>
    <Mascot motion={POSE[n.tone] || 'idle'} size={36} />
    <div className="toast-body"><div className="toast-title">{n.title}</div>{n.detail && <div className="toast-detail">{n.detail}</div>}</div>
    <button type="button" className="toast-x" aria-label={tx('TOAST_CLOSE')} title={tx('TOAST_CLOSE')} onClick={() => onClose(n.id)}><Icon d={I.close} size={14} /></button>
  </div>;
}

export default function ToastStack() {
  const list = useNotifications();
  const seen = useRef(0);
  const [toasts, setToasts] = useState([]);
  useEffect(() => {
    if (!list.length || list[0].id <= seen.current) return;
    const fresh = list.filter(n => n.id > seen.current);
    seen.current = list[0].id;
    setToasts(t => [...t, ...fresh].slice(-MAX_TOASTS)); // the oldest leaves first
  }, [list]);
  const remove = useCallback(id => setToasts(t => t.filter(x => x.id !== id)), []);
  return <div className="toast-stack" aria-live="polite">
    {toasts.map(n => <Toast key={n.id} n={n} onClose={remove} />)}
  </div>;
}

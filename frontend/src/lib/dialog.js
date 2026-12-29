/* An open dialog keeps the keyboard: Tab stays inside it, Escape closes it, and focus goes back to what opened it. */
import { useEffect, useRef } from 'react';

export function useDialog(open, onClose) {
  const box = useRef(null), close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    if (!open) return;
    const el = box.current, opener = document.activeElement;
    const items = () => [...el.querySelectorAll('button, a[href], input, select, textarea, summary')].filter(x => !x.disabled && x.tabIndex >= 0 && x.getClientRects().length);
    // a box marked tabIndex={-1} takes focus itself: its first button may be one a second Enter should not press
    if (!el.contains(opener)) (el.getAttribute('tabindex') === '-1' ? el : items()[0])?.focus();
    const key = e => {
      // another dialog lies on top of this one; a dialog left open in a hidden page keeps no keys
      if ([...document.querySelectorAll('.dlg')].filter(d => d.getClientRects().length).at(-1) !== el) return;
      if (e.key === 'Escape' && !e.isComposing) return close.current();
      if (e.key !== 'Tab') return;
      const list = items(), first = list[0], last = list.at(-1), at = document.activeElement;
      const out = !el.contains(at);
      if (out || at === el || at === (e.shiftKey ? first : last)) { e.preventDefault(); (e.shiftKey && !out ? last : first)?.focus(); }
    };
    document.addEventListener('keydown', key);
    return () => { document.removeEventListener('keydown', key); if (opener?.isConnected) opener.focus(); };
  }, [open]);
  return box;
}

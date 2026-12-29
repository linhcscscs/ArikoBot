/* Ctrl K: find a page or run a command by typing. Opens with no animation: it is a keyboard tool used all day. */
import { tx } from '../i18n/core.js';
import { useEffect, useState } from 'react';
import { flushSync } from 'react-dom';
import { useDialog } from '../lib/dialog.js';
import { Icon } from './Icon.jsx';

// "giong" finds "giọng"
const plain = s => s.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/\u0111/g, 'd');

export default function CommandPalette({ open, close, pages, commands }) {
  const [q, setQ] = useState(''), [at, setAt] = useState(0);
  const box = useDialog(open, close);
  useEffect(() => { if (open) { setQ(''); setAt(0); } }, [open]);
  useEffect(() => { if (open) document.getElementById('po' + at)?.scrollIntoView({ block: 'nearest' }); }, [open, at]);
  if (!open) return null;
  const want = plain(q.trim());
  const found = pages.filter(p => plain(p.name + ' ' + p.group).includes(want)).slice(0, want ? 8 : 5);
  const cmds = commands.filter(c => plain(c.name).includes(want)).map(c => ({ ...c, group: tx('PALETTE_COMMANDS') }));
  const items = [...found, ...cmds], sel = Math.min(at, items.length - 1);
  const run = i => { flushSync(close); items[i].run(); }; // closed first: the focus is back where it was, and what the command opens may take it from there
  const key = e => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); setAt((sel + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length); }
    else if (e.key === 'Enter' && items[sel]) { e.preventDefault(); run(sel); }
  };
  const row = (x, i) => <li key={i} className="o" role="option" id={'po' + i} aria-selected={i === sel} onMouseMove={() => i !== sel && setAt(i)} onClick={() => run(i)}>
    <Icon d={x.icon} /><span>{x.name}</span><small>{x.group}</small></li>;
  return <div className="dlg pal-scrim" ref={box} onMouseDown={e => e.target === e.currentTarget && close()}>
    <div className="pal" role="dialog" aria-modal="true" aria-label={tx('COMMAND_PALETTE')}>
      <div className="in"><Icon d="M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4" />
        <input type="text" value={q} placeholder={tx('FIND_PAGES_COMMANDS')} aria-label={tx('FIND_PAGES_SETTINGS_COMMANDS')} autoComplete="off" spellCheck="false"
          role="combobox" aria-expanded="true" aria-controls="pal-list" aria-autocomplete="list" aria-activedescendant={items.length ? 'po' + sel : undefined}
          onChange={e => { setQ(e.target.value); setAt(0); }} onKeyDown={key} /></div>
      <ul id="pal-list" role="listbox" aria-label={tx('COMMAND_PALETTE')}>
        {!items.length && <li className="none" role="presentation">{tx('NOTHING_MATCHES', q)}</li>}
        {found.length > 0 && <li className="g" role="presentation">{tx('PALETTE_PAGES')}</li>}
        {found.map(row)}
        {cmds.length > 0 && <li className="g" role="presentation">{tx('PALETTE_COMMANDS')}</li>}
        {cmds.map((c, i) => row(c, found.length + i))}
      </ul>
      <div className="ft"><span><kbd>↑</kbd> <kbd>↓</kbd> {tx('PALETTE_PICK')}</span><span><kbd>Enter</kbd> {tx('PALETTE_OPEN')}</span><span><kbd>Esc</kbd> {tx('PALETTE_CLOSE')}</span></div>
    </div>
  </div>;
}

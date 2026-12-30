/* The column of the open parent: Quick Find at the head (task U1), then its pages (data-tab) under
   group labels. Folds away with #side-fold; a row of tabs on narrow windows. */
import { useEffect } from 'react';
import { tx } from '../i18n/core.js';
import { I, Icon } from './Icon.jsx';

export default function Column({ mod, items, current, go, openPalette }) {
  // narrow windows scroll the tab row: keep the open tab in view, and all of the one the keys come to (the browser leaves a tab that is partly in view where it is, its ring cut by the edge)
  useEffect(() => { document.querySelector('#kids [aria-current=page]')?.scrollIntoView?.({ block: 'nearest', inline: 'center' }); }, [current, items.length]);
  const show = e => e.target.matches(':focus-visible') && e.target.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  return <aside className="col" aria-labelledby="col-title">
    <header><h1 id="col-title">{mod.name}</h1></header>
    <button type="button" className="menu-search" id="col-search" style={{ width: 'auto', margin: '10px 8px 0' }} aria-label={tx('FIND_PAGES_SETTINGS_COMMANDS')} aria-keyshortcuts="Control+K" onClick={openPalette}>
      <Icon d={I.search} size={16} /><span>{tx('QUICK_FIND')}</span><kbd className="kbd">Ctrl K</kbd></button>
    <nav className="kids" id="kids" aria-label={tx('FUNCTION')}>
      {items.map(k => k.section ? <span className="ksec" key={'s-' + k.section}>{k.section}</span>
        : <button type="button" key={k.id} className="ktab" data-tab={k.id} aria-current={k.id === current ? 'page' : undefined} onFocus={show} onClick={() => go(k.id)}>{k.name}</button>)}
    </nav>
  </aside>;
}

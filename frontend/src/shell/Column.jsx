/* The column of the open parent: its pages (data-tab) under group labels. Folds away with #side-fold; a row of tabs on narrow windows. */
import { useEffect } from 'react';
import { tx } from '../i18n/core.js';

export default function Column({ mod, items, current, go }) {
  // narrow windows scroll the tab row: keep the open tab in view, and all of the one the keys come to (the browser leaves a tab that is partly in view where it is, its ring cut by the edge)
  useEffect(() => { document.querySelector('#kids [aria-current=page]')?.scrollIntoView?.({ block: 'nearest', inline: 'center' }); }, [current, items.length]);
  const show = e => e.target.matches(':focus-visible') && e.target.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  return <aside className="col" aria-labelledby="col-title">
    <header><h1 id="col-title">{mod.name}</h1></header>
    <nav className="kids" id="kids" aria-label={tx('FUNCTION')}>
      {items.map(k => k.section ? <span className="ksec" key={'s-' + k.section}>{k.section}</span>
        : <button type="button" key={k.id} className="ktab" data-tab={k.id} aria-current={k.id === current ? 'page' : undefined} onFocus={show} onClick={() => go(k.id)}>{k.name}</button>)}
    </nav>
  </aside>;
}

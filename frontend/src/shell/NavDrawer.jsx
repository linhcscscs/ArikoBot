/* The navigation drawer (task U1): with the shell folded or on a narrow window, one Menu button on the
   TopBar opens this slide-over — all groups with their pages, Quick Find at the head, the pin that
   brings the sidebar back at the foot. Closes on a click outside, on Esc (useDialog) and on picking a page. */
import { tx } from '../i18n/core.js';
import { Fragment } from 'react';
import { useDialog } from '../lib/dialog.js';
import Mascot from '../components/Mascot.jsx';
import { Button } from '../components/ui.jsx';
import { I, Icon } from './Icon.jsx';
import './menu.css';

export default function NavDrawer({ open, onClose, onPin, parents, current, go, openPalette }) {
  const box = useDialog(open, onClose);
  if (!open) return null;
  return <>
    <div className="drawer-back" onMouseDown={onClose} />
    <aside className="drawer dlg" id="nav-drawer" role="dialog" aria-modal="true" aria-label={tx('NAV_DRAWER')} tabIndex={-1} ref={box}>
      <div className="drawer-head">
        <Mascot motion="idle" size={36} hover="wave" />
        <div><div className="drawer-title" translate="no">Ariko Bot</div><p className="hint" style={{ margin: 0 }}>{tx('DRAWER_SUB')}</p></div>
        <button type="button" className="icb" id="drawer-close" style={{ marginInlineStart: 'auto' }} aria-label={tx('CLOSE')} title={tx('CLOSE')} onClick={onClose}><Icon d={I.close} /></button>
      </div>
      <button type="button" className="menu-search" id="drawer-search" aria-label={tx('FIND_PAGES_SETTINGS_COMMANDS')} aria-keyshortcuts="Control+K" onClick={openPalette}>
        <Icon d={I.search} size={16} /><span>{tx('QUICK_FIND')}</span><kbd className="kbd">Ctrl K</kbd></button>
      <nav className="drawer-list" aria-label={tx('NAV_DRAWER')}>
        {parents.map(g => <Fragment key={g.id}>
          <div className="col-head">{g.name}</div>
          {g.pages.map(p => <button type="button" key={p.id} className={'col-item' + (p.id === current ? ' on' : '')} data-tab={p.id}
            aria-current={p.id === current ? 'page' : undefined} onClick={() => { go(p.id); onClose(); }}>
            <Icon d={g.icon} size={16} /><span>{p.name}</span></button>)}
        </Fragment>)}
      </nav>
      <div className="drawer-foot">
        <Button variant="accent" icon={I.panel} id="drawer-pin" onClick={onPin}>{tx('DRAWER_PIN')}</Button>
      </div>
    </aside>
  </>;
}

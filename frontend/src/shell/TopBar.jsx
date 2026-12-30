/* The top bar (task U1): one Menu button (collapse, or open the NavDrawer when the shell is in
   menu-mode), the breadcrumb, Neko on duty, chat and the notification bell. Theme, layout and language
   live in Settings, the AI account on the Translation page; Quick Find heads the Column and the drawer
   (the .find button stays here for the keyboard test, tests/ui_keys_test.js).
   ids kept for the automated tests and the Rust window: #side-fold, #chat-open (code-rules §4). */
import { tx } from '../i18n/core.js';
import { openChat } from '../modules/auto/agent/ChatWindow.jsx';
import JobPill from './JobPill.jsx';
import NotificationBell from './NotificationBell.jsx';
import { I, Icon } from './Icon.jsx';

export default function TopBar({ menuMode, drawerOpen, onMenu, mod, current, openPalette, chat, jobs, go, history, notifs }) {
  const menuLabel = menuMode ? tx('NAV_MENU_OPEN') : tx('HIDE_PAGE_COLUMN');
  return <header className="top">
    <button type="button" className="icb" id="side-fold" aria-controls={menuMode ? (drawerOpen ? 'nav-drawer' : undefined) : 'kids'} aria-expanded={menuMode ? drawerOpen : true}
      aria-label={menuLabel} title={menuLabel} onClick={onMenu}><Icon d={menuMode ? I.menu : I.panel} /></button>
    <div className="crumb"><span>{mod.name}</span><Icon d={I.chev} /><b>{current.name}</b></div>
    <button type="button" className="find" aria-label={tx('FIND_PAGES_SETTINGS_COMMANDS')} aria-keyshortcuts="Control+K" onClick={openPalette}>
      <Icon d={I.search} /><span>{tx('FIND_PAGES_COMMANDS')}</span><kbd>Ctrl K</kbd></button>
    <JobPill jobs={jobs} go={go} history={history} />
    {chat && <button type="button" className="icb" id="chat-open" aria-label={tx('CHAT_WITH_AGENT')} title={tx('CHAT_WITH_AGENT')} onClick={() => openChat()}><Icon d={I.chat} /></button>}
    <NotificationBell items={notifs.items} running={notifs.running} onRead={notifs.onRead} onReadAll={notifs.onReadAll} onClear={notifs.onClear} onNavigate={notifs.onNavigate} />
  </header>;
}

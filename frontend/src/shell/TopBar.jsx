/* The top bar: fold the column, where you are (when it is folded), find (Ctrl K), Neko on duty, chat, light / dark. */
import { tx } from '../i18n/core.js';
import { openChat } from '../modules/auto/agent/ChatWindow.jsx';
import JobPill from './JobPill.jsx';
import AccountSwitch from '../modules/system/translation/AccountSwitch.jsx';
import { I, Icon } from './Icon.jsx';

export default function TopBar({ fold, setFold, mod, current, openPalette, look, chat, jobs, go, history }) {
  const foldLabel = tx(fold ? 'SHOW_PAGE_COLUMN' : 'HIDE_PAGE_COLUMN'), lookLabel = look && tx(look.dark ? 'SWITCH_TO_LIGHT' : 'SWITCH_TO_DARK');
  return <header className="top">
    <button type="button" className="icb" id="side-fold" aria-controls="kids" aria-expanded={!fold} aria-label={foldLabel} title={foldLabel} onClick={() => setFold(!fold)}><Icon d={I.panel} /></button>
    <div className="crumb"><span>{mod.name}</span><Icon d={I.chev} /><b>{current.name}</b></div>
    <button type="button" className="find" aria-label={tx('FIND_PAGES_SETTINGS_COMMANDS')} aria-keyshortcuts="Control+K" onClick={openPalette}>
      <Icon d={I.search} /><span>{tx('FIND_PAGES_COMMANDS')}</span><kbd>Ctrl K</kbd></button>
    <JobPill jobs={jobs} go={go} history={history} />
    <AccountSwitch compact id="top-account" className="top-acct" />
    {chat && <button type="button" className="icb" id="chat-open" aria-label={tx('CHAT_WITH_AGENT')} title={tx('CHAT_WITH_AGENT')} onClick={() => openChat()}><Icon d={I.chat} /></button>}
    {look && <button type="button" className="icb" id="look" aria-label={lookLabel} title={lookLabel} onClick={look.flip}><Icon d={look.dark ? I.sun : I.moon} /></button>}
  </header>;
}

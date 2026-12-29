/* The frame (docs/design/ui-mockup-c.html): rail of parents, the column of the open parent's pages, the top bar, the page.
   All pages are mounted at once and hidden, so switching never loses what was typed. Built from modules/index.js: a later
   regrouping only changes that tree. */
import { tx } from '../i18n/core.js';
import { Component, useEffect, useState } from 'react';
import { useApp, JobsCtx } from '../context.jsx';
import { MODULES, features } from '../modules/index.js';
import { available } from '../lib/features.js';
import { chooseTheme } from '../lib/theme.js';
import ChatWindow, { openChat } from '../modules/auto/agent/ChatWindow.jsx';
import NeedModule from '../modules/system/settings/NeedModule.jsx';
import GuideLink from '../modules/home/guide/GuideLink.jsx';
import FirstRun from '../modules/system/settings/FirstRun.jsx';
import NeedGate from '../components/NeedGate.jsx';
import Rail from './Rail.jsx';
import Column from './Column.jsx';
import TopBar from './TopBar.jsx';
import CommandPalette from './CommandPalette.jsx';
import { keepFocus } from './keepFocus.js';
import { useJobs } from './JobPill.jsx';
import { I } from './Icon.jsx';

/* a parent's column in order: its pages, and { section } labels that start a group */
const kids = m => [...(m.features || []), ...(m.children || [])]
  .flatMap(k => k.section ? [k] : k.features || k.children ? features(k) : [k]).filter(k => k.section || available(k.id));
export const TABS = MODULES.flatMap(m => kids(m).filter(k => !k.section).map(f => ({ ...f, module: m.id })));

/* all pages are mounted at once: one that fails to draw must not blank the others */
class PaneGuard extends Component {
  state = { error: null };
  static getDerivedStateFromError(error) { return { error }; }
  render() { return this.state.error ? <div className="res err" role="alert">{tx('THIS_PAGE_FAILED_RELOAD_APP', String(this.state.error?.message || this.state.error))}</div> : this.props.children; }
}

/* the light / dark in use; the other looks are chosen in the settings */
function useLook() {
  const [look, setLook] = useState(() => document.documentElement.dataset.theme);
  useEffect(() => {
    const f = () => setLook(document.documentElement.dataset.theme);
    window.addEventListener('vt-theme', f);
    return () => window.removeEventListener('vt-theme', f);
  }, []);
  return ['light', 'dark'].includes(look) && { dark: look === 'dark', flip: () => chooseTheme(look === 'dark' ? 'light' : 'dark') };
}

// pages outside Đăng bài whose API only the ASP.NET server has: hidden on the plain Python server, like the share pages
const NET_ONLY = ['download', 'shorts', 'thumbnail', 'channels', 'compose'];

export default function Shell({ banner }) {
  const { hidden, tab: wanted, go, posting } = useApp();
  const shown = TABS.filter(t => !hidden.includes(t.id) && !hidden.includes(t.tabOf) && (posting || (t.module !== 'share' && !NET_ONLY.includes(t.id))));
  const at = shown.find(t => t.id === wanted); // a page that is a tab of another (tabOf) opens that page
  const current = (at?.tabOf && shown.find(t => t.id === at.tabOf)) || at || shown[0];
  const parents = MODULES.map(m => ({ ...m, first: shown.find(t => t.module === m.id) })).filter(m => m.first);
  const mod = parents.find(m => m.id === current.module);
  // labels stay only when a page of theirs is left
  const column = kids(mod).filter(k => k.section || shown.some(t => t.id === k.id && !t.tabOf)).filter((k, i, a) => !k.section || (a[i + 1] && !a[i + 1].section));
  const [fold, setFoldState] = useState(() => { try { return localStorage.getItem('vt-side') === 'mini'; } catch { return false; } }); // blocked or full: expanded
  const setFold = on => { setFoldState(on); try { localStorage.setItem('vt-side', on ? 'mini' : ''); } catch { /* blocked or full: choice lives until the page closes */ } };
  const [palette, setPalette] = useState(false);
  useEffect(() => {
    const key = e => { if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'k') { e.preventDefault(); setPalette(p => !p); } };
    document.addEventListener('keydown', key);
    return () => document.removeEventListener('keydown', key);
  }, []);
  // a control that takes itself away or is switched off: the focus goes to the nearest one left, not to the body
  useEffect(keepFocus, []);
  // the page of the focused control went away (a "go to" button, the palette opened from it): the new page takes the focus
  useEffect(() => { const e = document.activeElement; if (e !== document.body && !e.getClientRects().length) document.getElementById('main').focus({ preventScroll: true }); }, [current.id]);
  const look = useLook();
  const chat = !hidden.includes('agent');
  const jobs = useJobs();
  const history = shown.find(t => t.id === 'history');
  const pages = shown.map(t => ({ id: t.id, name: t.name, group: parents.find(m => m.id === t.module).name, icon: parents.find(m => m.id === t.module).icon, run: () => go(t.id) }));
  const commands = [
    { name: tx('CMD_NEW_VIDEO'), icon: I.film, run: () => go('video') },
    look && { name: tx('CMD_LIGHT_DARK'), icon: look.dark ? I.sun : I.moon, run: look.flip },
    shown.some(t => t.id === 'settings') && { name: tx('CMD_CHOOSE_THEME'), icon: I.image, run: () => { go('settings'); setTimeout(() => document.getElementById('theme')?.scrollIntoView({ block: 'start' })); } },
    { name: tx('CMD_PAGE_COLUMN'), icon: I.panel, run: () => setFold(!fold) },
    chat && { name: tx('CHAT_WITH_AGENT'), icon: I.chat, run: () => openChat() },
  ].filter(Boolean);

  return <JobsCtx.Provider value={jobs}><div className={'app' + (fold ? ' fold' : '')}>
    <a className="skip" href="#main" onClick={e => { e.preventDefault(); document.getElementById('main').focus(); }}>{tx('SKIP_TO_CONTENT')}</a>
    <Rail parents={parents} current={mod.id} go={go} busy={!!jobs.run && history && history.module !== mod.id ? history.module : null} />
    <Column mod={mod} items={column} current={current.id} go={go} />
    <TopBar fold={fold} setFold={setFold} mod={mod} current={current} openPalette={() => setPalette(true)} look={look} chat={chat} jobs={jobs} go={go} history={history} />
    <main id="main" tabIndex={-1}><div className="wrap">
      <header className="page-head"><h2>{current.name}</h2><p>{current.about}</p>{shown.some(t => t.id === 'guide') && <GuideLink page={current.id} />}</header>
      {banner}
      <FirstRun />
      <NeedModule />
      {shown.filter(t => !t.tabOf).map(({ id, Page, needs }) => <section key={id} id={'pane-' + id} className={'pane' + (id === current.id ? ' on' : '')}><PaneGuard><NeedGate needs={needs}><Page active={id === current.id} /></NeedGate></PaneGuard></section>)}
    </div></main>
    {chat && <ChatWindow />}
    <CommandPalette open={palette} close={() => setPalette(false)} pages={pages} commands={commands} />
  </div></JobsCtx.Provider>;
}

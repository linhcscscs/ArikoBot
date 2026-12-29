/* Start-up: which page (#hash, Back / Forward), the update banner, and the frame (shell/Shell.jsx) around the pages. */
import { tx } from './i18n/core.js';
import { useCallback, useEffect, useState } from 'react';
import { AppProvider, useApp } from './context.jsx';
import { api } from './lib/api.js';
import Shell, { TABS } from './shell/Shell.jsx';
import UpdateDialog from './modules/system/settings/UpdateDialog.jsx';
import { openUpdate } from './modules/system/settings/UpdateCard.jsx';

const fromHash = () => TABS.find(t => t.id === location.hash.slice(1).split('/')[0])?.id || 'home'; // #guide/video: a part of a page

function Banner() {
  const { setup } = useApp();
  const [update, setUpdate] = useState(null);
  // the periodic check runs in the background: keep looking for what it found
  useEffect(() => {
    const look = () => api('/api/update').then(setUpdate).catch(() => {});
    look();
    const first = setTimeout(look, 10000), t = setInterval(look, 60000);
    window.addEventListener('vt-update-saved', look);
    return () => { clearTimeout(first); clearInterval(t); window.removeEventListener('vt-update-saved', look); };
  }, []);
  if (!setup.ready && setup.message) return <div className="banner" role="alert">{setup.message}</div>;
  return <>
    <UpdateDialog found={update} />
    {['available', 'ready'].includes(update?.state) && !update.snoozed && <div className="banner" role="status">{tx('UPDATE_AVAILABLE', update.latest, <button type="button" className="btn" onClick={() => openUpdate(update)}>{tx('VIEW_UPDATE')}</button>)}</div>}
  </>;
}

export default function App() {
  const [tab, setTab] = useState(fromHash);
  const [posting, setPosting] = useState(true); // the plain Python server has no posting API: hide that module there
  // every page is a history entry: Back and Forward move between pages, a #link opens one
  const go = useCallback(id => { setTab(id); if (location.hash !== '#' + id) history.pushState(null, '', '#' + id); }, []);
  useEffect(() => {
    const back = () => setTab(fromHash());
    window.addEventListener('popstate', back);
    return () => window.removeEventListener('popstate', back);
  }, []);
  useEffect(() => { fetch('/api/social/accounts').then(r => { if (r.status === 404) setPosting(false); }).catch(() => {}); }, []);
  // the Rust window has taken over: drop this interface (and all its polling) rather than run both
  const [moved, setMoved] = useState(false);
  useEffect(() => {
    const leave = () => { setMoved(true); window.close(); }; // a tab the user opened may refuse to close: say so instead
    window.addEventListener('vt-moved', leave);
    return () => window.removeEventListener('vt-moved', leave);
  }, []);
  if (moved) return <div className="langpick"><h1>Ariko Bot</h1><p>{tx('NOW_IN_RUST_WINDOW')}</p><button type="button" className="btn pri" onClick={() => location.reload()}>{tx('USE_THIS_WINDOW_AGAIN')}</button></div>;
  return <AppProvider nav={{ tab, go, posting }}><Shell banner={<Banner />} /></AppProvider>;
}

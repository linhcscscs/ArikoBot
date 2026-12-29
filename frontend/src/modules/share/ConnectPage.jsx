/* Connecting the social accounts, with the steps to get each credential. */
import { tx, named } from '../../i18n/core.js';
import { useCallback, useEffect, useState } from 'react';
import { api } from '../../lib/api.js';
import { Card, Field, Text, Msg } from '../../components/ui.jsx';
import { YouTubeGuide, FacebookGuide, ThreadsGuide } from './connect/Guides.jsx';
import Session from './connect/Session.jsx';

const State = ({ on, yes, no = tx('NOT_CONNECTED') }) => <span className={on ? 'ok' : 'hint'}>{on ? yes : no}</span>;

export default function ConnectPage({ active }) {
  const [acc, setAcc] = useState({});
  const [v, setV] = useState({ clientId: '', clientSecret: '', pageId: '', pageToken: '', threadsToken: '' });
  const [msg, setMsg] = useState({});
  const set = k => value => setV(o => ({ ...o, [k]: value }));
  const say = (card, m) => setMsg({ [card]: m });
  const load = useCallback(() => api('/api/social/accounts').then(setAcc).catch(e => say('yt', { text: e.message })), []);
  useEffect(() => {
    if (!active) return;
    load();
    window.addEventListener('focus', load); // back from the Google sign-in tab
    return () => window.removeEventListener('focus', load);
  }, [active, load]);

  const [sending, setSending] = useState(''); // the card whose connect request is on its way: pressed again, it would connect twice
  const youtube = async () => {
    const win = window.open('about:blank'); // opened inside the click, or the browser blocks it
    setSending('yt');
    try {
      const r = await api('/api/social/youtube', { body: { clientId: v.clientId, clientSecret: v.clientSecret } });
      set('clientSecret')('');
      if (win) win.location = r.url;
      say('yt', { ok: true, text: win ? tx('SIGN_GOOGLE_TAB_JUST_OPENED_THEN') : <a href={r.url} target="_blank" rel="noopener noreferrer">{tx('NEW_TAB_BLOCKED_CLICK_TO_SIGN_IN')}</a> });
    } catch (e) { win?.close(); say('yt', { text: e.message }); }
    setSending('');
  };
  const connect = async (card, url, body, done, clear) => {
    setSending(card);
    try { const r = await api(url, { body }); set(clear)(''); say(card, { ok: true, text: done(r) }); load(); }
    catch (e) { say(card, { text: e.message }); }
    setSending('');
  };
  const disconnect = async platform => { if (!confirm(tx('DISCONNECT_THIS_ACCOUNT'))) return; await api('/api/social/accounts/' + platform, { method: 'DELETE' }).catch(e => alert(e.message)); load(); };
  const [busy, setBusy] = useState('');
  const refresh = async (card, platform) => {
    setBusy(platform);
    // still signed in: say so, a token too young to renew changes nothing on the page; otherwise the lines below tell what is wrong
    try { const s = await api(`/api/social/accounts/${platform}/refresh`, { body: {} }); say(card, s.reconnect || new Date(s.retryAt) > Date.now() ? null : { ok: true, text: tx('SESSION_KEPT') }); } catch (e) { say(card, { text: e.message }); }
    setBusy(''); load();
  };
  const session = (card, platform) => <Session s={acc.sessions?.[platform]} busy={busy === platform} onRefresh={() => refresh(card, platform)} />;
  const off = (on, platform) => on ? <button type="button" className="pick" onClick={() => disconnect(platform)}>{tx('DISCONNECT')}</button> : null;

  return <>
    <Card>
      <h3>YouTube <State on={acc.youtube} yes={tx('CONNECTED')} /></h3>
      <YouTubeGuide redirect={location.origin + '/api/social/youtube/callback'} />
      <div className="grid">
        <Field label="Client ID"><Text value={v.clientId} onChange={set('clientId')} autoComplete="off" /></Field>
        <Field label="Client secret"><Text type="password" value={v.clientSecret} onChange={set('clientSecret')} autoComplete="off" /></Field>
      </div>
      <div className="actions"><button type="button" className="go" disabled={sending === 'yt'} onClick={youtube}>{tx('CONNECT_YOUTUBE')}</button>{off(acc.youtube, 'youtube')}</div><Msg msg={msg.yt} />
      {session('yt', 'youtube')}
    </Card>
    <Card>
      <h3>Facebook Page <State on={acc.facebook} yes={'✓ ' + acc.facebook} /></h3>
      <FacebookGuide />
      <div className="grid">
        <Field label="Page ID"><Text value={v.pageId} onChange={set('pageId')} inputMode="numeric" autoComplete="off" /></Field>
        <Field label="Page access token"><Text type="password" value={v.pageToken} onChange={set('pageToken')} autoComplete="off" /></Field>
      </div>
      <div className="actions"><button type="button" className="go" disabled={sending === 'fb'}
        onClick={() => connect('fb', '/api/social/facebook', { pageId: v.pageId.trim(), token: v.pageToken }, r => named(tx('PAGE_CONNECTED'), r.name), 'pageToken')}>{tx('CONNECT_PAGE')}</button>{off(acc.facebook, 'facebook')}</div><Msg msg={msg.fb} />
      {session('fb', 'facebook')}
    </Card>
    <Card>
      <h3>Instagram <State on={acc.instagram} yes={tx('LINKED_VIA_PAGE')} no={tx('NONE_YET')} /></h3>
      <p className="hint">{tx('SHARES_CONNECTION_FACEBOOK_PAGE_ABOVE_PAGE')}</p>
    </Card>
    <Card>
      <h3>Threads <State on={acc.threads} yes={'✓ @' + acc.threads} /></h3>
      <ThreadsGuide />
      <Field label="Threads access token"><Text type="password" value={v.threadsToken} onChange={set('threadsToken')} autoComplete="off" /></Field>
      <div className="actions"><button type="button" className="go" disabled={sending === 'th'}
        onClick={() => connect('th', '/api/social/threads', { token: v.threadsToken }, r => tx('CONNECTED_2', r.name), 'threadsToken')}>{tx('CONNECT_THREADS')}</button>{off(acc.threads, 'threads')}</div><Msg msg={msg.th} />
      {session('th', 'threads')}
    </Card>
    <Card title={tx('OTHER_NETWORK')}>
      <p className="hint">{tx('POSTING_TIKTOK_SHOPEE_VIDEO_NOT_SUPPORTED')}</p>
      <p className="hint">{tx('TOKENS_ENCRYPTED_STORED_ONLY_MACHINE_ITEMS')}</p>
    </Card>
  </>;
}

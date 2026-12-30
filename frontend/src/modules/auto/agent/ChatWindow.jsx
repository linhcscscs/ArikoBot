/* A chat window with an agent, available from every tab. The agent may propose one app action at a time (when allowed on the
   Agent page): it shows here as a card and runs only when the user presses its button. */
import { tx, fromServer, listed } from '../../../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useApp } from '../../../state/AppContext.jsx';
import { api } from '../../../lib/api.js';
import { Select, Area, Check } from '../../../components/ui.jsx';
import Mascot from '../../../components/Mascot.jsx';
import { setOpen as openJob } from '../../home/handoff.js';
import { T as NODES } from '../../../lib/workflow.js';
import { MODULES } from '../../meta.js';
import { leaves } from '../../../lib/features.js';

const STATES = { running: 'AGENT_ACT_STATUS_RUNNING', done: 'AGENT_ACT_STATUS_DONE', dropped: 'AGENT_ACT_STATUS_DROPPED', expired: 'AGENT_ACT_STATUS_EXPIRED' };
const pageName = id => MODULES.flatMap(leaves).find(f => f.id === id)?.name || id; // the server only knows the page's id
const said = p => p.action === 'open_page' && p.summaryArgs?.[0] ? tx('AGENT_ACT_SUM_OPEN_PAGE', pageName(p.summaryArgs[0])) : fromServer(p.summaryCode, p.summaryArgs, p.summary);
const state = p => p.status === 'failed' ? tx('AGENT_ACT_STATUS_FAILED', fromServer(p.result?.code, p.result?.args, p.result?.text || '')) : tx(STATES[p.status] || 'AGENT_ACT_STATUS_RUNNING');

export const openChat = id => window.dispatchEvent(new CustomEvent('vt-chat', { detail: id }));

export default function ChatWindow() {
  const { s, tab, go, setVideoPatch, draft, patchDraft } = useApp();
  const [open, setOpen] = useState(false);
  const [agents, setAgents] = useState([]);
  const [id, setId] = useState('');
  const [chat, setChat] = useState([]);
  const [text, setText] = useState('');
  const [waiting, setWaiting] = useState(''); // the question being answered
  const [error, setError] = useState('');
  const [actions, setActions] = useState([]); // newest first
  const [deciding, setDeciding] = useState(''); // the proposal whose button was pressed
  const [tell, setTell] = useState(false); // send the page id along: off until the user ticks it
  const [log, setLog] = useState(false); // the list of past actions is unfolded
  const [offline, setOffline] = useState(''); // the look every 5 seconds failed; gone with the next one that works
  const end = useRef(null);
  const back = useRef(null); // what had the focus before the window opened
  const asked = useRef(''); // the agent the pending question went to
  const shown = useRef(''); // an answer for an agent that is no longer picked is dropped

  const load = useCallback(one => Promise.all([api('/api/agent/agents/' + one), api(`/api/agent/agents/${one}/actions`)])
    .then(([x, list]) => { if (one === shown.current) { setChat(x.chat); setActions(list); setOffline(''); } }).catch(e => setOffline(e.message)), []);
  useEffect(() => {
    const show = e => { back.current = document.activeElement; setOpen(true); document.getElementById('chat-text')?.focus(); if (e.detail) setId(e.detail); };
    window.addEventListener('vt-chat', show);
    return () => window.removeEventListener('vt-chat', show);
  }, []);
  useEffect(() => {
    if (!open) return;
    api('/api/agent').then(x => { setAgents(x.agents); setId(old => x.agents.some(a => a.id === old) ? old : x.agents[0].id); setError(''); }).catch(e => setError(e.message));
  }, [open]);
  // messages from Telegram or Discord land in the same history: look again now and then
  useEffect(() => {
    if (!open || !id) return;
    shown.current = id;
    load(id);
    const t = setInterval(() => load(id), 5000);
    return () => clearInterval(t);
  }, [open, id, load]);
  const pendingCount = actions.filter(p => p.status === 'pending').length;
  useEffect(() => { end.current?.scrollIntoView({ block: 'nearest' }); }, [chat.length, waiting, pendingCount]);

  const send = async () => {
    const question = text.trim();
    if (!question || waiting) return;
    asked.current = id; setWaiting(question); setText(''); setError('');
    try {
      const r = await api(`/api/agent/agents/${id}/ask`, { body: { text: question, provider: s.refine, model: s.rmodel, url: s.rurl, key: s.rkey, ...(tell ? { context: { page: tab, job: draft.jobId || null } } : {}) } }); // the job handed between pages: open_clips / open_thumbnail need its id
      if (r.refused?.length) setError(tx('AGENT_ACT_REFUSED', r.refused.map(x => fromServer(x.code, x.args, x.text)).join('; ')));
    } catch (e) { setError(e.message); setText(t => t || question); }
    await load(id);
    setWaiting('');
    window.dispatchEvent(new Event('vt-chat-sent'));
  };

  /* the user's answer to a proposal; an approved "open" action fills the page in and goes there */
  const decide = async (p, yes) => {
    setDeciding(p.id); setError('');
    try {
      const done = await api(`/api/agent/agents/${id}/actions/${p.id}`, { body: { do: yes } });
      const o = done.result?.open;
      if (o?.video) setVideoPatch(o.video);
      if (o?.draft) patchDraft(o.draft);
      if (o) go(o.page);
      if (done.status === 'failed') setError(state(done));
      if (done.result?.id) setLog(true); // the started job's link is there
    } catch (e) { setError(e.message); }
    setDeciding('');
    await load(id);
    window.dispatchEvent(new Event('vt-chat-sent'));
    document.getElementById('chat-text')?.focus(); // the pressed button is gone
  };
  // the page may have changed since, and taken the button away
  const close = () => { setOpen(false); (back.current?.getClientRects().length ? back.current : document.getElementById('chat-open'))?.focus(); };
  const show = p => { if (p.result.page === 'history') openJob(p.result.id); go(p.result.page); };

  if (!open) return null; // opened from the menu footer
  const name = agents.find(a => a.id === id)?.name || tx('AGENT');
  const pending = waiting && asked.current === id; // not in another agent's log
  return <section className="chat" id="chat" role="dialog" aria-label={tx('CHAT_WITH_AGENT')} onKeyDown={e => { if (e.key === 'Escape' && !e.nativeEvent.isComposing) close(); }}>
    <header><Mascot motion={waiting ? 'thinking' : 'idle'} hover="wink" size={34} /><Select aria-label={tx('AGENT')} value={id} onChange={setId} options={agents.map(a => [a.id, a.name])} />
      <button type="button" className="pick" id="chat-close" aria-label={tx('CLOSE_CHAT_WINDOW')} onClick={close}>✕</button></header>
    <div className="log" aria-live="polite">
      {chat.length === 0 && !pending && <p className="hint">{tx('NO_MESSAGES_YET_USES_AI_CHOSEN')}</p>}
      {chat.filter(t => t.role !== 'action').slice(-60).map((t, i) => <p key={i} translate="no" className={t.role === 'user' ? 'me' : 'it'}><b>{t.role === 'user' ? t.who || tx('YOU') : name}</b>{t.text}</p>)}
      {pending && <><p className="me"><b>{tx('YOU')}</b>{waiting}</p><p className="it hint">{tx('IS_THINKING', name)}</p></>}
      {actions.filter(p => p.status === 'pending' || p.id === deciding).reverse().map(p => <div key={p.id} className="res" role="group" aria-label={tx('AGENT_ACT_PROPOSES')}>
        <b>{tx('AGENT_ACT_PROPOSES')}</b><div translate="no" style={{ overflowWrap: 'anywhere' }}>{said(p)}</div>
        {/* what the summary only counts or cuts: the steps of a workflow, the whole text to read aloud or post */}
        {p.args?.steps && <p className="hint">{tx('AGENT_ACT_STEPS', listed(p.args.steps.split(',').map(t => NODES[t]?.title || t)))}</p>}
        {(p.args?.text || p.args?.description) && <details className="hint"><summary>{tx('AGENT_ACT_FULL_TEXT')}</summary>
          <div translate="no" style={{ whiteSpace: 'pre-wrap', maxHeight: 200, overflow: 'auto' }}>{p.args.text || p.args.description}</div></details>}
        {p.id === deciding ? <p className="hint">{tx('AGENT_ACT_STATUS_RUNNING')}</p> : <div className="pathrow" style={{ marginTop: 8 }}>
          <button type="button" className="btn pri act-do" onClick={() => decide(p, true)}>{tx('AGENT_ACT_DO')}</button>
          <button type="button" className="pick act-skip" onClick={() => decide(p, false)}>{tx('AGENT_ACT_SKIP')}</button>
          <span className="hint">{tx('AGENT_ACT_EXPIRES', new Date(p.expires).toLocaleTimeString(document.documentElement.lang || 'vi'))}</span></div>}
      </div>)}
      <div ref={end} />
    </div>
    {(error || offline) && <div className="res err" role="alert">{error || offline}</div>}
    {actions.some(p => p.status !== 'pending') && <details className="hint" id="chat-actions" open={log} onToggle={e => setLog(e.currentTarget.open)}><summary>{tx('AGENT_ACT_LOG', actions.filter(p => p.status !== 'pending').length)}</summary>
      <div style={{ maxHeight: 140, overflow: 'auto', overflowWrap: 'anywhere' }}>{actions.filter(p => p.status !== 'pending').map(p => <div key={p.id} translate="no">{said(p)} — {state(p)}
        {p.status === 'done' && p.result?.id && <> <button type="button" className="pick" onClick={() => show(p)}>{tx('AGENT_ACT_SEE_RESULT')}</button></>}</div>)}</div>
    </details>}
    <form onSubmit={e => { e.preventDefault(); send(); }}>
      <Area id="chat-text" autoFocus rows="2" aria-label={tx('TYPE_MESSAGE_PRESS_ENTER_SEND')} value={text} onChange={setText} maxLength="4000" placeholder={tx('TYPE_MESSAGE_PRESS_ENTER_SEND')}
        onKeyDown={e => { if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); send(); } }} />
      <button className="btn pri" id="chat-send" disabled={!!waiting || !text.trim()}>{tx('SEND')}</button>
    </form>
    <Check small id="chat-tell" checked={tell} onChange={setTell}>{tx('AGENT_ACT_TELL_PAGE')}</Check>
  </section>;
}

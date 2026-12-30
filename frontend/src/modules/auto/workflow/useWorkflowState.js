/* Workflow persistence, multi-tab sync, undo/redo history, and server run polling. */
import { tx } from '../../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { store, storeEdit } from '../../../lib/prefs.js';
import { api } from '../../../lib/api.js';
import { cleanStore, serverJob, onServer, uid } from '../../../lib/workflow.js';

const load = () => { try { return cleanStore(JSON.parse(localStorage.getItem('vt-workflow'))); } catch { return cleanStore(null); } };
const isRunBusy = r => r.status === 'queued' || r.status === 'running';
const changes = (from, to) => {
  const was = new Map(from.flows.map(f => [f.id, JSON.stringify(f)]));
  return {
    put: to.flows.filter(f => was.get(f.id) !== JSON.stringify(f)),
    del: [...was.keys()].filter(id => !to.flows.some(f => f.id === id)),
    current: to.current !== from.current ? to.current : null,
  };
};
const none = c => !c.put.length && !c.del.length && c.current === null;
const apply = (onto, c) => {
  const flows = onto.flows.filter(f => !c.del.includes(f.id)).map(f => c.put.find(p => p.id === f.id) || f);
  return cleanStore({ current: c.current ?? onto.current, flows: [...flows, ...c.put.filter(p => !flows.some(f => f.id === p.id))] });
};

export function useWorkflowState({ active, s, common, skills, style, refreshVoices, setFiles, setMsg, setLink }) {
  const [all, setAll] = useState(load);
  const [runs, setRuns] = useState([]);
  const hist = useRef({}), lastEdit = useRef('');
  const g = all.flows.find(f => f.id === all.current);
  const server = onServer(g);
  const listening = server && g.nodes.some(n => n.type.startsWith('t_') && n.type !== 't_manual');
  const update = change => setAll(old => ({ ...old, flows: old.flows.map(f => f.id === old.current ? { ...f, ...change(f) } : f) }));
  const log = hist.current[g.id] ??= { past: [], future: [] };

  const remember = (key = '') => {
    if (key && key === lastEdit.current) return;
    lastEdit.current = key;
    log.past.push({ nodes: g.nodes, edges: g.edges });
    if (log.past.length > 100) log.past.shift();
    log.future = [];
  };
  const edit = (change, key) => { remember(key); update(change); };
  const step = back => {
    const was = (back ? log.past : log.future).pop();
    lastEdit.current = '';
    if (!was) return;
    (back ? log.future : log.past).push({ nodes: g.nodes, edges: g.edges });
    setLink(null);
    const id = g.id;
    setAll(old => ({ ...old, flows: old.flows.map(f => f.id === id ? { ...f, ...was } : f) }));
  };

  const save = useRef(null), leave = useRef(null), base = useRef(all), tuned = useRef('');
  const shared = () => { const { refine_key, ...x } = common(); return x; };
  const jobs = (a, keep, settings) => ({ ...a, flows: a.flows.map(f => onServer(f) ? { ...f, job: keep(f) || serverJob(f, skills, settings, style) } : f) });
  tuned.current ||= JSON.stringify([shared(), skills, style]);
  const adopt = (saved, from) => {
    setAll(now => {
      const next = apply(saved, changes(from, now));
      if (next.flows.some(f => f.id === now.current)) next.current = now.current;
      base.current = { ...saved, current: next.current };
      return next;
    });
  };
  save.current = () => {
    const c = changes(base.current, all), settings = shared(), key = JSON.stringify([settings, skills, style]), retune = key !== tuned.current;
    if (none(c) && !retune) return;
    tuned.current = key;
    const sent = all, from = base.current, mineIds = new Set(c.put.map(f => f.id));
    storeEdit('vt-workflow', text => {
      let raw; try { raw = JSON.parse(text); } catch { /* none yet */ }
      const had = new Map((raw?.flows || []).map(f => [f?.id, f?.job]));
      return JSON.stringify(jobs(apply(raw ? cleanStore(raw) : from, c), f => !retune && !mineIds.has(f.id) && had.get(f.id), settings));
    }).then(text => { let saved; try { saved = cleanStore(JSON.parse(text)); } catch { return; } adopt(saved, sent); }, () => adopt(load(), sent));
  };
  leave.current = () => { const c = changes(base.current, all); if (!none(c)) store('vt-workflow', JSON.stringify(jobs(apply(localStorage.getItem('vt-workflow') === null ? base.current : load(), c), () => null, shared()))); };

  useEffect(() => {
    const other = e => { if (e.key !== 'vt-workflow' || e.newValue === null) return; hist.current = {}; adopt(load(), base.current); };
    window.addEventListener('storage', other);
    return () => window.removeEventListener('storage', other);
  }, []);
  useEffect(() => {
    const timer = setTimeout(() => save.current(), 300);
    return () => clearTimeout(timer);
  }, [all, skills, style, s.accents, s.refine, s.rmodel, s.rurl, s.exp, s.name, s.gloss]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const bye = () => leave.current();
    window.addEventListener('pagehide', bye);
    return () => window.removeEventListener('pagehide', bye);
  }, []);
  useEffect(() => { if (active) refreshVoices(); }, [active, refreshVoices]);

  const shownId = useRef('');
  shownId.current = g.id;
  const poll = () => { const id = g.id; return api('/api/flows/runs?flow=' + id).then(r => { if (id === shownId.current) setRuns(r); }).catch(() => {}); };
  const working = runs.some(r => r.flow === g.id && isRunBusy(r));
  useEffect(() => {
    if (!active || !server) return;
    poll();
    if (!working && !(g.enabled && listening)) return;
    const timer = setInterval(poll, working ? 1000 : 5000);
    return () => clearInterval(timer);
  }, [active, server, g.id, g.enabled, listening, working]); // eslint-disable-line react-hooks/exhaustive-deps

  const shown = server ? runs.filter(r => r.flow === g.id) : [];
  const statusOf = id => shown[0]?.nodes?.[id];
  const open = (change, note) => { lastEdit.current = ''; setLink(null); setAll(change); setFiles({}); setMsg(note || null); };
  const addFlow = f => {
    const added = { ...f, id: uid('f'), enabled: false };
    if (all.flows.length >= 50) return setMsg({ text: tx('AT_MOST_50_WORKFLOWS') });
    open(old => ({ current: added.id, flows: [...old.flows, added] }));
  };
  const copyFlow = () => addFlow({ name: g.name + ' (2)', edges: g.edges, nodes: g.nodes.map(n => n.type === 't_webhook' ? { ...n, config: { token: uid('', 16) } } : n) });
  const dropFlow = () => {
    if (!confirm(tx('DELETE_THIS_WORKFLOW'))) return;
    delete hist.current[g.id];
    open(old => cleanStore({ flows: old.flows.filter(f => f.id !== old.current) }));
  };

  return { all, g, server, listening, log, shown, working, statusOf, update, remember, edit, step, save, poll, open, addFlow, copyFlow, dropFlow };
}

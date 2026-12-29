/* Drag-and-drop workflow editor. Graph logic lives in lib/workflow.js; this file is the canvas. A workflow of video
   blocks only runs from this page; with any other block (trigger, condition, HTTP…) the server runs it (Flows.cs). */
import { tx } from '../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { store, storeEdit, flush } from '../../lib/prefs.js';
import { useApp } from '../../context.jsx';
import { api, toForm, download } from '../../lib/api.js';
import { T, W, HEAD, MAX_NODES, GROUPS, TEMPLATES, clean, cleanStore, forExport, reach, compile, serverJob, onServer, newNode, uid } from '../../lib/workflow.js';
import { useJob, JobResult } from '../../components/job.jsx';
import WorkflowNode from './workflow/WorkflowNode.jsx';
import RunList from './workflow/RunList.jsx';
import GuideLink from '../home/guide/GuideLink.jsx';
import './workflow/workflow.css';

const load = () => { try { return cleanStore(JSON.parse(localStorage.getItem('vt-workflow'))); } catch { return cleanStore(null); } };
const curve = (a, b) => { const dx = Math.max(50, Math.abs(b[0] - a[0]) / 2); return `M${a[0]},${a[1]} C${a[0] + dx},${a[1]} ${b[0] - dx},${b[1]} ${b[0]},${b[1]}`; };
const busy = r => r.status === 'queued' || r.status === 'running';
/* what `to` changed against `from`, per workflow: put (added or edited), del (deleted), current (another one picked) */
const changes = (from, to) => {
  const was = new Map(from.flows.map(f => [f.id, JSON.stringify(f)]));
  return { put: to.flows.filter(f => was.get(f.id) !== JSON.stringify(f)), del: [...was.keys()].filter(id => !to.flows.some(f => f.id === id)), current: to.current !== from.current ? to.current : null };
};
const none = c => !c.put.length && !c.del.length && c.current === null;
/* those changes made to another copy of the list: what it holds and this page did not touch stays as it is there */
const apply = (onto, c) => {
  const flows = onto.flows.filter(f => !c.del.includes(f.id)).map(f => c.put.find(p => p.id === f.id) || f);
  return cleanStore({ current: c.current ?? onto.current, flows: [...flows, ...c.put.filter(p => !flows.some(f => f.id === p.id))] });
};

export default function WorkflowPage({ active }) {
  const { s, common, setup, skills, refreshVoices, hidden, style } = useApp();
  const [all, setAll] = useState(load);
  const [wire, setWire] = useState(null);
  const [msg, setMsg] = useState(null);
  const [files, setFiles] = useState({}); // node id -> chosen File (never stored)
  const [find, setFind] = useState('');
  const [zoom, setZoom] = useState(1);
  const [blocks, setBlocks] = useState(() => window.innerWidth > 820); // the floating block list
  const [runs, setRuns] = useState([]);
  const [starting, setStarting] = useState(false); // a second click must not queue a second run
  const [link, setLink] = useState(null); // keyboard: {id, side} of the block a connection starts from
  const world = useRef(null), canvas = useRef(null), chooser = useRef(null);
  const hist = useRef({}), lastEdit = useRef(''); // workflow id -> {past, future} of {nodes, edges}; memory only
  const job = useJob();

  const g = all.flows.find(f => f.id === all.current);
  const server = onServer(g);
  const listening = server && g.nodes.some(n => n.type.startsWith('t_') && n.type !== 't_manual');
  const update = change => setAll(old => ({ ...old, flows: old.flows.map(f => f.id === old.current ? { ...f, ...change(f) } : f) }));
  const log = hist.current[g.id] ??= { past: [], future: [] };
  /* key: repeated edits of the same thing (typing in one box, arrow moves of one block) make one undo step */
  const remember = (key = '') => {
    if (key && key === lastEdit.current) return;
    lastEdit.current = key;
    log.past.push({ nodes: g.nodes, edges: g.edges });
    if (log.past.length > 100) log.past.shift();
    log.future = [];
  };
  const edit = (change, key) => { remember(key); update(change); };
  /* back: undo, else redo; goes through setAll like any edit, so the save effect stores it */
  const step = back => {
    const was = (back ? log.past : log.future).pop();
    lastEdit.current = '';
    if (!was) return;
    (back ? log.future : log.past).push({ nodes: g.nodes, edges: g.edges });
    setLink(null);
    const id = g.id;
    setAll(old => ({ ...old, flows: old.flows.map(f => f.id === id ? { ...f, ...was } : f) }));
  };

  /* Only what this window changed is written, onto the list the app has at that moment (storeEdit): a window left open on an
     older list (the desktop window, a browser tab) never puts back a workflow deleted, a trigger switched off or a token changed
     elsewhere. base: the list as the app had it when this window last read or wrote it; all - base = this window's edits. */
  const save = useRef(null), leave = useRef(null), base = useRef(all), tuned = useRef('');
  const shared = () => { const { refine_key, ...x } = common(); return x; };
  const jobs = (a, keep, settings) => ({ ...a, flows: a.flows.map(f => onServer(f) ? { ...f, job: keep(f) || serverJob(f, skills, settings, style) } : f) });
  tuned.current ||= JSON.stringify([shared(), skills, style]); // the AI settings, skills and subtitle style the saved video parts were made with
  /* take another copy of the list, keeping what this window changed and has not saved yet */
  const adopt = (saved, from) => {
    setAll(now => { // base moves together with the list shown, so all - base stays this window's own edits
      const next = apply(saved, changes(from, now));
      if (next.flows.some(f => f.id === now.current)) next.current = now.current; // the workflow shown stays shown
      base.current = { ...saved, current: next.current };
      return next;
    });
  };
  save.current = () => {
    const c = changes(base.current, all), settings = shared(), key = JSON.stringify([settings, skills, style]), retune = key !== tuned.current;
    if (none(c) && !retune) return; // nothing of this window's own: an untouched window writes nothing
    tuned.current = key;
    const sent = all, from = base.current, mineIds = new Set(c.put.map(f => f.id));
    // the server runs from what is saved, so the video part is saved already turned into job settings: for the workflows edited
    // here, or for all when the AI settings or skills changed here; the others keep the job saved with them
    storeEdit('vt-workflow', text => {
      let raw; try { raw = JSON.parse(text); } catch { /* none yet */ }
      const had = new Map((raw?.flows || []).map(f => [f?.id, f?.job]));
      return JSON.stringify(jobs(apply(raw ? cleanStore(raw) : from, c), f => !retune && !mineIds.has(f.id) && had.get(f.id), settings));
    }).then(text => { let saved; try { saved = cleanStore(JSON.parse(text)); } catch { return; } adopt(saved, sent); }, () => adopt(load(), sent)); // edits made since stay this window's; refused: the stored list again
  };
  /* a page closed or reloaded cannot wait for the app's copy: this browser's copy plus the edits, kept for the next start
     shortcut: when this browser's copy is older than the app's, the next start sends it; upgrade by queueing the edits instead */
  leave.current = () => { const c = changes(base.current, all); if (!none(c)) store('vt-workflow', JSON.stringify(jobs(apply(localStorage.getItem('vt-workflow') === null ? base.current : load(), c), () => null, shared()))); };
  useEffect(() => { // another tab saved, or this window was shown again (prefs.js): take its copy, keeping this window's own edits
    const other = e => {
      if (e.key !== 'vt-workflow' || e.newValue === null) return;
      hist.current = {}; adopt(load(), base.current);
    };
    window.addEventListener('storage', other);
    return () => window.removeEventListener('storage', other);
  }, []);
  useEffect(() => { // once the dragging or typing pauses, not on every move
    const timer = setTimeout(() => save.current(), 300);
    return () => clearTimeout(timer);
  }, [all, skills, style, s.accents, s.refine, s.rmodel, s.rurl, s.exp, s.name, s.gloss]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const bye = () => leave.current();
    window.addEventListener('pagehide', bye);
    return () => window.removeEventListener('pagehide', bye);
  }, []);
  useEffect(() => { if (active) refreshVoices(); }, [active, refreshVoices]);

  const shownId = useRef(''); // a late answer for another workflow must not replace this one's runs
  shownId.current = g.id;
  const poll = () => { const id = g.id; return api('/api/flows/runs?flow=' + id).then(r => { if (id === shownId.current) setRuns(r); }).catch(() => {}); }; // the plain Python server has no engine
  const working = runs.some(r => r.flow === g.id && busy(r));
  useEffect(() => {
    if (!active || !server) return;
    poll();
    if (!working && !(g.enabled && listening)) return;
    const timer = setInterval(poll, working ? 1000 : 5000);
    return () => clearInterval(timer);
  }, [active, server, g.id, g.enabled, listening, working]); // eslint-disable-line react-hooks/exhaustive-deps
  const shown = server ? runs.filter(r => r.flow === g.id) : [];
  const statusOf = id => shown[0]?.nodes?.[id];

  useEffect(() => {
    if (!active) return;
    /* Ctrl Z / Ctrl Y / Ctrl Shift Z; a box keeps its own undo, and an open dialog (Ctrl K palette too) keeps the keys */
    const key = e => {
      const k = e.key.toLowerCase();
      if (!(e.ctrlKey || e.metaKey) || e.altKey || (k !== 'z' && k !== 'y') || e.target.closest?.('input, textarea, select, [contenteditable], [role=dialog]') || document.querySelector('[aria-modal=true]')) return;
      e.preventDefault(); step(k === 'z' && !e.shiftKey);
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  });
  useEffect(() => { // ctrl + wheel zooms the canvas, not the whole page
    const el = canvas.current;
    const wheel = e => { if (e.ctrlKey) { e.preventDefault(); zoomBy(e.deltaY < 0 ? 0.1 : -0.1); } };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, []);
  const zoomBy = d => setZoom(z => Math.min(1.5, Math.max(0.4, Math.round((z + d) * 10) / 10)));

  const node = id => g.nodes.find(n => n.id === id);
  const at = ev => { const r = world.current.getBoundingClientRect(); return [(ev.clientX - r.left) / zoom, (ev.clientY - r.top) / zoom]; };
  const port = (id, out, side = 0) => { const n = node(id); return [n.x + (out ? W : 0), n.y + HEAD / 2 + side * 30]; };
  const freeId = () => { let i = g.nodes.length + 1; while (g.nodes.some(n => n.id === 'n' + i)) i++; return 'n' + i; };

  const full = () => { if (g.nodes.length < MAX_NODES) return false; setMsg({ text: tx('AT_MOST_BLOCKS_PER_WORKFLOW', MAX_NODES) }); return true; };
  /* a trigger added to a workflow that had none must not be live at once */
  const addNode = (type, x, y) => { if (full()) return; const added = newNode(type, freeId(), x, y); edit(f => ({ nodes: [...f.nodes, added], ...(listening ? {} : { enabled: false }) })); };
  /* a block added by click lands on the first free cell in view, not on top of another block; a full view cascades as before */
  const freeSpot = () => {
    const c = canvas.current, x0 = c.scrollLeft / zoom + 30, y0 = c.scrollTop / zoom + 30;
    const right = x0 + (c.clientWidth - 250) / zoom - W, bottom = y0 + (c.clientHeight - 150) / zoom - 240;
    const taken = [...world.current.querySelectorAll('.wf-node')].map(el => [el.offsetLeft, el.offsetTop, el.offsetWidth, el.offsetHeight]);
    for (let y = y0; y <= bottom; y += 260) for (let x = x0; x <= right; x += W + 30)
      if (!taken.some(([l, t, w, h]) => x < l + w + 10 && x + W + 10 > l && y < t + h + 10 && y + 240 > t)) return [x, y];
    const k = g.nodes.length % 6;
    return [x0 + k * 30, y0 + k * 40];
  };
  const copyNode = id => {
    if (full()) return;
    const n = node(id), added = { ...newNode(n.type, freeId(), n.x + 40, n.y + 40), config: structuredClone(n.config) };
    if (n.type === 't_webhook') added.config.token = uid('', 16);
    edit(f => ({ nodes: [...f.nodes, added] }));
  };
  const addEdge = (a, b, side) => {
    if (a === b || !T[node(b).type].ins || !T[node(a).type].outs || g.edges.some(e => e[0] === a && e[1] === b && (e[2] || 0) === side)) return;
    if (reach(g.edges, b).has(a)) return setMsg({ text: tx('CONNECTION_WOULD_CREATE_LOOP') });
    edit(f => ({ edges: [...f.edges, side ? [a, b, 1] : [a, b]] }));
  };
  const remove = id => edit(f => ({ nodes: f.nodes.filter(n => n.id !== id), edges: f.edges.filter(e => e[0] !== id && e[1] !== id) }));
  const wired = (a, b, side) => g.edges.some(x => x[0] === a && x[1] === b && (x[2] || 0) === side);
  /* an existing wire is removed, a new one goes through addEdge (no doubles, no loops) */
  const toggleEdge = (a, b, side) => wired(a, b, side) ? edit(f => ({ edges: f.edges.filter(x => !(x[0] === a && x[1] === b && (x[2] || 0) === side)) })) : addEdge(a, b, side);
  /* the "connect to…" list of a block: every block with an input, both outputs of a condition */
  const targets = n => [0, 1].slice(0, T[n.type].outs).flatMap(side => g.nodes.flatMap((m, i) => m.id === n.id || !T[m.type].ins ? [] : [[m.id + ' ' + side,
    (T[n.type].outs > 1 ? tx(side ? 'FALSE' : 'TRUE') + ' → ' : '') + (wired(n.id, m.id, side) ? tx('WF_DISCONNECT', T[m.type].title + ' ' + (i + 1)) : T[m.type].title + ' ' + (i + 1))]]));
  /* without a mouse: Tab walks the blocks left to right, arrows move the focused block (Shift: further), Delete removes it,
     Enter opens its fields, C starts a connection here (Shift: the "false" output) and Enter on another block ends it */
  const nodeKey = (e, id) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const d = e.shiftKey ? 50 : 10, move = { ArrowLeft: [-d, 0], ArrowRight: [d, 0], ArrowUp: [0, -d], ArrowDown: [0, d] }[e.key], k = e.key.toLowerCase();
    if (e.key === 'Tab') {
      const order = [...g.nodes].sort((a, b) => a.x - b.x || a.y - b.y), next = order[order.findIndex(n => n.id === id) + (e.shiftKey ? -1 : 1)];
      if (next) { e.preventDefault(); canvas.current.querySelector(`.wf-node[data-id="${next.id}"]`)?.focus(); }
      return;
    }
    if (!move && !['Delete', 'Enter', 'Escape'].includes(e.key) && k !== 'c' || e.key === 'Escape' && !link) return;
    e.preventDefault();
    if (move) {
      edit(f => ({ nodes: f.nodes.map(m => m.id === id ? { ...m, x: Math.min(2600 - W, Math.max(0, m.x + move[0])), y: Math.min(1800 - HEAD, Math.max(0, m.y + move[1])) } : m) }), id + ':move');
      e.currentTarget.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    } else if (e.key === 'Delete') { setLink(null); remove(id); canvas.current.querySelector('.wf-node:not([data-id="' + id + '"])')?.focus(); }
    else if (e.key === 'Escape') { setLink(null); setMsg(null); }
    else if (e.key === 'Enter' && link) { setLink(null); setMsg(null); if (node(link.id)) toggleEdge(link.id, id, link.side); }
    else if (e.key === 'Enter') e.currentTarget.querySelector('.wf-body :is(input, select, textarea)')?.focus();
    else if (T[node(id).type].outs) { const side = e.shiftKey && T[node(id).type].outs > 1 ? 1 : 0; setLink({ id, side }); setMsg({ ok: true, text: tx('CONNECTING_FROM_ENTER_ON_TARGET_ESC_CANCELS', T[node(id).type].title) }); }
  };

  /* follow the pointer until it is released */
  const drag = (move, up) => {
    const end = ev => { window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', end); window.removeEventListener('pointercancel', end); up?.(ev); };
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', end); window.addEventListener('pointercancel', end);
  };
  const startWire = (e, id, side) => {
    e.preventDefault();
    const from = port(id, true, side);
    drag(ev => setWire(curve(from, at(ev))), ev => {
      setWire(null);
      const t = document.elementFromPoint(ev.clientX, ev.clientY);
      const target = t?.closest('.port.in')?.dataset.node || t?.closest('.wf-node')?.dataset.id;
      if (target) addEdge(id, target, side);
    });
  };
  const startMove = (e, id) => {
    e.preventDefault();
    const n = node(id), [px, py] = at(e), ox = px - n.x, oy = py - n.y;
    let moved = false; // a press without a move is no undo step
    drag(ev => {
      if (!moved) { moved = true; remember(); }
      const [x, y] = at(ev);
      update(f => ({ nodes: f.nodes.map(m => m.id === id ? { ...m, x: Math.max(0, Math.round(x - ox)), y: Math.max(0, Math.round(y - oy)) } : m) }));
    });
  };
  const startPan = e => {
    if (e.button !== 0 || e.target.closest('.wf-node, .wf-hit')) return;
    const el = canvas.current, x = e.clientX + el.scrollLeft, y = e.clientY + el.scrollTop;
    drag(ev => { el.scrollLeft = x - ev.clientX; el.scrollTop = y - ev.clientY; });
  };

  const open = (change, note) => { lastEdit.current = ''; setLink(null); setAll(change); setFiles({}); setMsg(note || null); }; // block ids repeat across workflows
  const addFlow = base => {
    const added = { ...base, id: uid('f'), enabled: false };
    if (all.flows.length >= 50) return setMsg({ text: tx('AT_MOST_50_WORKFLOWS') });
    open(old => ({ current: added.id, flows: [...old.flows, added] }));
  };
  const copyFlow = () => addFlow({ name: g.name + ' (2)', edges: g.edges, nodes: g.nodes.map(n => n.type === 't_webhook' ? { ...n, config: { token: uid('', 16) } } : n) });
  const dropFlow = () => {
    if (!confirm(tx('DELETE_THIS_WORKFLOW'))) return;
    delete hist.current[g.id];
    open(old => cleanStore({ flows: old.flows.filter(f => f.id !== old.current) }));
  };

  const runOnServer = async () => {
    const { refine_key, ...shared } = common();
    const compiled = serverJob(g, skills, shared, style);
    if (compiled?.error) return setMsg({ text: compiled.error });
    // a source nothing leads into gets no {{url}} / {{path}}: say which box is empty instead of a failed run
    const bare = g.nodes.find(n => (n.type === 'source_link' || n.type === 'source_local') && !g.edges.some(e => e[1] === n.id) && !(n.config.url ?? n.config.path ?? '').trim());
    if (bare) return setMsg({ text: tx(bare.type === 'source_link' ? 'ENTER_LINK_SOURCE_NODE' : 'ENTER_PATH_SOURCE_NODE') });
    setStarting(true);
    try {
      save.current();
      if (!await flush()) return setMsg({ text: tx('WORKFLOW_NOT_SAVED_NOT_RUN') }); // the server would run the older copy
      // the last run was cut after its post block began: posts may be scheduled already, so a new run asks first (sure only on yes)
      try { await api(`/api/flows/${g.id}/run`, { body: {} }); }
      catch (e) { if (e.code !== 'LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS') throw e; if (!confirm(e.message)) return; await api(`/api/flows/${g.id}/run`, { body: { sure: true } }); }
      poll();
    } catch (e) { setMsg({ text: e.message }); }
    finally { setStarting(false); }
  };
  const run = () => {
    setMsg(null);
    if (server) return runOnServer();
    const p = compile(g, skills, !!s.refine, style);
    if (p.error) return setMsg({ text: p.error });
    const file = files[p.src.id];
    if (p.kind === 'voice') {
      if (p.src.type !== 'source_file' || !file) return setMsg({ text: tx('VOICE_TRAINING_NEEDS_SOURCE_NODE_FILE') });
      const c = p.cfg;
      return job.run(() => api('/api/voices', { body: toForm({ file, name: c.name, lang: c.lang, ranges: c.ranges, denoise: c.denoise, isolate: c.isolate }) })).then(refreshVoices);
    }
    const body = { ...p.cfg, ...common(), ...p.override };
    if (p.src.type === 'source_link') {
      const url = (p.src.config.url || '').trim();
      if (!url) return setMsg({ text: tx('ENTER_LINK_SOURCE_NODE') });
      return job.run(() => api('/api/jobs/url', { body: { ...body, url, src: body.src || null, voice: body.voice || null } }));
    }
    const local = p.src.type === 'source_local', path = (p.src.config.path || '').trim();
    if (local ? !path : !file) return setMsg({ text: local ? tx('ENTER_PATH_SOURCE_NODE') : tx('CHOOSE_FILE_SOURCE_NODE') });
    job.run(() => api('/api/jobs', { body: toForm({ ...body, ...(local ? { local_path: path } : { file }) }) }));
  };
  const stop = id => api(`/api/flows/runs/${id}/stop`, { body: {} }).then(poll).catch(e => setMsg({ text: e.message }));

  const exportJson = () => download('workflow.json', JSON.stringify(forExport(g), null, 1));
  const importJson = async e => {
    const f = e.target.files[0]; e.target.value = '';
    if (!f) return;
    let why = '';
    try {
      if (f.size > 1e6) throw new Error(why = tx('TOO_LARGE'));
      const data = JSON.parse(await f.text());
      if (!Array.isArray(data.nodes)) throw new Error(why = tx('MISSING_NODES'));
      const graph = clean(data);
      // a file from someone else must not start by itself or reach into this machine's network
      for (const n of graph.nodes) { if (n.type === 'http') n.config.local = false; if (n.type === 't_webhook') n.config.token = uid('', 16); }
      remember();
      update(() => ({ ...graph, enabled: false }));
      setFiles({});
      setMsg({ ok: true, text: tx('IMPORTED_NODES_RESELECT_FILE_SOURCE_NODE', graph.nodes.length) });
    } catch { setMsg({ text: tx('INVALID_WORKFLOW_JSON_FILE') + (why && ` (${why})`) }); }
  };

  const word = find.trim().toLowerCase();
  return <div className="wf-screen">
    <div className="wf-top">
    <div className="wf-bar">
      <select id="wf-list" aria-label={tx('WORKFLOW')} value={g.id} onChange={e => { const id = e.target.value; open(old => ({ ...old, current: id })); }}>
        {all.flows.map(f => <option key={f.id} value={f.id} translate="no">{f.enabled ? '● ' : ''}{f.name}</option>)}</select>
      <input type="text" id="wf-name" value={g.name} maxLength="80" aria-label={tx('WORKFLOW_NAME')} onChange={e => { const name = e.target.value; update(() => ({ name })); }} />
      <button type="button" className="btn" id="wf-new" title={tx('NEW')} aria-label={tx('NEW')} onClick={() => addFlow({ name: tx('WORKFLOW') + ' ' + (all.flows.length + 1), nodes: [], edges: [] })}>＋</button>
      <button type="button" className="btn" title={tx('DUPLICATE')} aria-label={tx('DUPLICATE')} onClick={copyFlow}>⧉</button>
      <button type="button" className="btn" title={tx('DELETE_WORKFLOW')} aria-label={tx('DELETE_WORKFLOW')} onClick={dropFlow}>🗑</button>
      {listening && <label className="chk">{tx('TRIGGERS_ON', <input type="checkbox" id="wf-enabled" checked={g.enabled} onChange={e => { const enabled = e.target.checked; update(() => ({ enabled })); }} />)}</label>}
    </div>
    <div className="wf-bar">
      <button type="button" className="btn pri" id="wf-run" disabled={server ? starting : !setup.ready || job.busy} onClick={run}>{tx('RUN_WORKFLOW')}</button>
      <select id="wf-template" value="" title={tx('TEMPLATE')} aria-label={tx('TEMPLATE')} onChange={e => { const t = TEMPLATES.find(x => x[0] === e.target.value); if (t) edit(() => t[1]()); }}>
        <option value="">✨ {tx('TEMPLATE')}</option>{TEMPLATES.map(([code]) => <option key={code} value={code}>{tx(code)}</option>)}</select>
      <button type="button" className="btn" title={tx('DELETE_ALL')} aria-label={tx('DELETE_ALL')} onClick={() => edit(() => ({ nodes: [], edges: [] }))}>⌫</button>
      <button type="button" className="btn" id="wf-undo" title={tx('UNDO') + ' (Ctrl+Z)'} aria-label={tx('UNDO')} disabled={!log.past.length} onClick={() => step(true)}>↶</button>
      <button type="button" className="btn" id="wf-redo" title={tx('REDO') + ' (Ctrl+Y)'} aria-label={tx('REDO')} disabled={!log.future.length} onClick={() => step(false)}>↷</button>
      <button type="button" className="btn" title={tx('EXPORT_JSON')} aria-label={tx('EXPORT_JSON')} onClick={exportJson}>⤓</button>
      <button type="button" className="btn" id="wf-import" title={tx('IMPORT_JSON_2', '')} aria-label={tx('IMPORT_JSON_2', '')} onClick={() => chooser.current.click()}>⤒</button>
      <input type="file" ref={chooser} accept=".json,application/json" hidden onChange={importJson} />
      {!hidden.includes('guide') && <GuideLink page="workflow" />}{/* this page shows no header */}
    </div>
    </div>
    {/* Tab follows the screen from the top: the block list, its button under it, the canvas, the zoom buttons at its foot */}
    <div className="wf-palette" hidden={!blocks}>
      <input type="search" className="wf-find" value={find} placeholder={tx('SEARCH_NODES')} aria-label={tx('SEARCH_NODES')} onChange={e => setFind(e.target.value)} />
      {GROUPS.map(([group, types]) => {
        const hits = types.filter(t => !word || (T[t].title + ' ' + t).toLowerCase().includes(word));
        return !!hits.length && <div key={group} className="wf-cat"><span className="wf-group">{group}</span>
          {hits.map(type => <button type="button" draggable key={type} data-type={type} className="wf-pal" style={{ '--c': T[type].color }}
            onDragStart={e => e.dataTransfer.setData('text/plain', type)}
            onClick={() => addNode(type, ...freeSpot())}>{T[type].icon} {T[type].title}</button>)}
        </div>;
      })}
    </div>
    <button type="button" className="btn wf-blocks" aria-expanded={blocks} onClick={() => setBlocks(!blocks)}>☰ {tx('WORKFLOW_BLOCKS')}</button>
    <div id="wf-canvas" ref={canvas} onPointerDown={startPan} onDragOver={e => e.preventDefault()}
      onDrop={e => { e.preventDefault(); const type = e.dataTransfer.getData('text/plain'); if (Object.hasOwn(T, type)) { const [x, y] = at(e); addNode(type, x - W / 2, y - 18); } }}>
      <div className="wf-sizer" style={{ width: 2600 * zoom, height: 1800 * zoom }}>
        <div id="wf-world" ref={world} style={{ transform: `scale(${zoom})` }}>
          <svg id="wf-svg">
            {g.edges.map(([a, b, side = 0], i) => <g key={a + '-' + b + '-' + side}><path d={curve(port(a, true, side), port(b, false))} className="wf-edge" />
              <path d={curve(port(a, true, side), port(b, false))} className="wf-hit" onClick={() => edit(f => ({ edges: f.edges.filter((_, k) => k !== i) }))}><title>{tx('CLICK_TO_REMOVE_THE_CONNECTION')}</title></path></g>)}
            {wire && <path d={wire} className="wf-edge tmp" />}
          </svg>
          {g.nodes.map((n, i) => <WorkflowNode key={g.id + n.id} node={n} index={i + 1} fileName={files[n.id]?.name} status={statusOf(n.id)} linking={link?.id === n.id} onRemove={remove} onCopy={copyNode} onWire={startWire} onMove={startMove} onKey={nodeKey}
              targets={T[n.type].outs ? targets(n) : []} onLink={toggleEdge}
            onFile={f => setFiles({ ...files, [n.id]: f })}
            onConfig={(k, value) => edit(f => ({ nodes: f.nodes.map(m => m.id === n.id ? { ...m, config: { ...m.config, [k]: value } } : m) }), n.id + ':' + k)} />)}
        </div>
      </div>
    </div>
    <div className="wf-zoombar">
      <button type="button" className="btn" aria-label={tx('ZOOM_OUT')} onClick={() => zoomBy(-0.1)}>−</button>
      <button type="button" className="btn" id="wf-zoom" onClick={() => setZoom(1)}>{Math.round(zoom * 100)}%</button>
      <button type="button" className="btn" aria-label={tx('ZOOM_IN')} onClick={() => zoomBy(0.1)}>+</button>
    </div>
    <div className="wf-dock">
      {msg && <div className={'res' + (msg.ok ? '' : ' err')} role={msg.ok ? 'status' : 'alert'}>{msg.text}</div>}
      {!g.nodes.length && <p className="res hint">{tx('DRAG_BLOCKS_FROM_TOP_BAR_ONTO')}</p>}
      {server && <p className="res hint">{tx('WORKFLOW_RUNS_SERVER_EVEN_BROWSER_CLOSED')}</p>}
      {server ? <RunList runs={shown} nodes={g.nodes} onStop={stop} /> : <JobResult state={job.state} />}
    </div>
  </div>;
}

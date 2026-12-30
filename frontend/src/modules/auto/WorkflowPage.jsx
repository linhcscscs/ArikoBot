/* Drag-and-drop workflow editor. Graph logic in lib/workflow.js; state/actions/UI in workflow/*. */
import { tx } from '../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { download } from '../../lib/api.js';
import { T, W, HEAD, MAX_NODES, GROUPS, TEMPLATES, forExport, reach, newNode, uid } from '../../lib/workflow.js';
import { useJobRunner } from '../../hooks/useJobRunner.js';
import { Button } from '../../components/ui.jsx';
import { I } from '../../shell/Icon.jsx';
import { useWorkflowState } from './workflow/useWorkflowState.js';
import { useWorkflowActions } from './workflow/useWorkflowActions.js';
import WorkflowToolbar from './workflow/WorkflowToolbar.jsx';
import WorkflowCanvas from './workflow/WorkflowCanvas.jsx';
import WorkflowRunPanel from './workflow/WorkflowRunPanel.jsx';
import WorkflowListView from './workflow/WorkflowListView.jsx';
import './workflow/workflow.css';

const curve = (a, b) => { const dx = Math.max(50, Math.abs(b[0] - a[0]) / 2); return `M${a[0]},${a[1]} C${a[0] + dx},${a[1]} ${b[0] - dx},${b[1]} ${b[0]},${b[1]}`; };

export default function WorkflowPage({ active }) {
  const { s, common, setup, skills, refreshVoices, hidden, style } = useApp();
  const [wire, setWire] = useState(null), [msg, setMsg] = useState(null), [files, setFiles] = useState({});
  const [find, setFind] = useState(''), [zoom, setZoom] = useState(1), [viewMode, setViewMode] = useState('canvas');
  const [blocks, setBlocks] = useState(() => window.innerWidth > 820);
  const [starting, setStarting] = useState(false), [link, setLink] = useState(null);
  const world = useRef(null), canvas = useRef(null), chooser = useRef(null);
  const job = useJobRunner('/api/jobs');
  const wf = useWorkflowState({ active, s, common, skills, style, refreshVoices, setFiles, setMsg, setLink });
  const { all, g, server, listening, log, shown, working, statusOf, update, remember, edit, step, save, poll, open, addFlow, copyFlow, dropFlow } = wf;
  const { run, stop, importJson } = useWorkflowActions({ g, server, s, common, skills, style, files, setFiles, setMsg, setStarting, save, poll, job, refreshVoices, remember, update });

  useEffect(() => {
    if (!active) return;
    const key = e => {
      const k = e.key.toLowerCase();
      if (!(e.ctrlKey || e.metaKey) || e.altKey || (k !== 'z' && k !== 'y') || e.target.closest?.('input, textarea, select, [contenteditable], [role=dialog]') || document.querySelector('[aria-modal=true]')) return;
      e.preventDefault(); step(k === 'z' && !e.shiftKey);
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  });
  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    const wheel = e => { if (e.ctrlKey) { e.preventDefault(); zoomBy(e.deltaY < 0 ? 0.1 : -0.1); } };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, [viewMode]);

  const zoomBy = d => setZoom(z => Math.min(1.5, Math.max(0.4, Math.round((z + d) * 10) / 10)));
  const node = id => g.nodes.find(n => n.id === id);
  const at = ev => { const r = world.current.getBoundingClientRect(); return [(ev.clientX - r.left) / zoom, (ev.clientY - r.top) / zoom]; };
  const freeId = () => { let i = g.nodes.length + 1; while (g.nodes.some(n => n.id === 'n' + i)) i++; return 'n' + i; };
  const full = () => { if (g.nodes.length < MAX_NODES) return false; setMsg({ text: tx('AT_MOST_BLOCKS_PER_WORKFLOW', MAX_NODES) }); return true; };
  const addNode = (type, x, y) => { if (full()) return; edit(f => ({ nodes: [...f.nodes, newNode(type, freeId(), x, y)], ...(listening ? {} : { enabled: false }) })); };
  const freeSpot = () => {
    const c = canvas.current, x0 = (c?.scrollLeft || 0) / zoom + 30, y0 = (c?.scrollTop || 0) / zoom + 30;
    const right = x0 + ((c?.clientWidth || 800) - 250) / zoom - W, bottom = y0 + ((c?.clientHeight || 600) - 150) / zoom - 240;
    const taken = [...(world.current?.querySelectorAll('.wf-node') || [])].map(el => [el.offsetLeft, el.offsetTop, el.offsetWidth, el.offsetHeight]);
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
  const alignNodes = () => {
    const sorted = [...g.nodes].sort((a, b) => a.x - b.x || a.y - b.y);
    edit(f => ({ nodes: f.nodes.map(m => { const i = sorted.findIndex(x => x.id === m.id); return { ...m, x: 40 + (i % 4) * (W + 50), y: 40 + Math.floor(i / 4) * 240 }; }) }));
  };
  const addEdge = (a, b, side) => {
    if (a === b || !T[node(b).type].ins || !T[node(a).type].outs || g.edges.some(e => e[0] === a && e[1] === b && (e[2] || 0) === side)) return;
    if (reach(g.edges, b).has(a)) return setMsg({ text: tx('CONNECTION_WOULD_CREATE_LOOP') });
    edit(f => ({ edges: [...f.edges, side ? [a, b, 1] : [a, b]] }));
  };
  const remove = id => edit(f => ({ nodes: f.nodes.filter(n => n.id !== id), edges: f.edges.filter(e => e[0] !== id && e[1] !== id) }));
  const wired = (a, b, side) => g.edges.some(x => x[0] === a && x[1] === b && (x[2] || 0) === side);
  const toggleEdge = (a, b, side) => wired(a, b, side) ? edit(f => ({ edges: f.edges.filter(x => !(x[0] === a && x[1] === b && (x[2] || 0) === side)) })) : addEdge(a, b, side);
  const targets = n => [0, 1].slice(0, T[n.type].outs).flatMap(side => g.nodes.flatMap((m, i) => m.id === n.id || !T[m.type].ins ? [] : [[m.id + ' ' + side,
    (T[n.type].outs > 1 ? tx(side ? 'FALSE' : 'TRUE') + ' → ' : '') + (wired(n.id, m.id, side) ? tx('WF_DISCONNECT', T[m.type].title + ' ' + (i + 1)) : T[m.type].title + ' ' + (i + 1))]]));

  const nodeKey = (e, id) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const d = e.shiftKey ? 50 : 10, move = { ArrowLeft: [-d, 0], ArrowRight: [d, 0], ArrowUp: [0, -d], ArrowDown: [0, d] }[e.key], k = e.key.toLowerCase();
    if (e.key === 'Tab') {
      const order = [...g.nodes].sort((a, b) => a.x - b.x || a.y - b.y), next = order[order.findIndex(n => n.id === id) + (e.shiftKey ? -1 : 1)];
      if (next) { e.preventDefault(); canvas.current?.querySelector(`.wf-node[data-id="${next.id}"]`)?.focus(); }
      return;
    }
    if (!move && !['Delete', 'Enter', 'Escape'].includes(e.key) && k !== 'c' || e.key === 'Escape' && !link) return;
    e.preventDefault();
    if (move) { edit(f => ({ nodes: f.nodes.map(m => m.id === id ? { ...m, x: Math.min(2600 - W, Math.max(0, m.x + move[0])), y: Math.min(1800 - HEAD, Math.max(0, m.y + move[1])) } : m) }), id + ':move'); e.currentTarget.scrollIntoView({ block: 'nearest', inline: 'nearest' }); }
    else if (e.key === 'Delete') { setLink(null); remove(id); canvas.current?.querySelector('.wf-node:not([data-id="' + id + '"])')?.focus(); }
    else if (e.key === 'Escape') { setLink(null); setMsg(null); }
    else if (e.key === 'Enter' && link) { setLink(null); setMsg(null); if (node(link.id)) toggleEdge(link.id, id, link.side); }
    else if (e.key === 'Enter') e.currentTarget.querySelector('.wf-body :is(input, select, textarea)')?.focus();
    else if (T[node(id).type].outs) { const side = e.shiftKey && T[node(id).type].outs > 1 ? 1 : 0; setLink({ id, side }); setMsg({ ok: true, text: tx('CONNECTING_FROM_ENTER_ON_TARGET_ESC_CANCELS', T[node(id).type].title) }); }
  };

  const drag = (move, up) => {
    const end = ev => { window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', end); window.removeEventListener('pointercancel', end); up?.(ev); };
    window.addEventListener('pointermove', move); window.addEventListener('pointerup', end); window.addEventListener('pointercancel', end);
  };
  const startWire = (e, id, side) => {
    e.preventDefault();
    const n = node(id), from = [n.x + W, n.y + HEAD / 2 + side * 30];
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
    let moved = false;
    drag(ev => { if (!moved) { moved = true; remember(); } const [x, y] = at(ev); update(f => ({ nodes: f.nodes.map(m => m.id === id ? { ...m, x: Math.max(0, Math.round(x - ox)), y: Math.max(0, Math.round(y - oy)) } : m) })); });
  };
  const startPan = e => {
    if (e.button !== 0 || e.target.closest('.wf-node, .wf-hit')) return;
    const el = canvas.current, x = e.clientX + el.scrollLeft, y = e.clientY + el.scrollTop;
    drag(ev => { el.scrollLeft = x - ev.clientX; el.scrollTop = y - ev.clientY; });
  };

  const word = find.trim().toLowerCase(), isBusy = server ? (starting || working) : job.busy;
  return <div className="wf-screen">
    <WorkflowToolbar all={all} g={g} listening={listening} busy={isBusy} canRun={server ? !starting : setup.ready && !job.busy}
      canUndo={!!log.past.length} canRedo={!!log.future.length} viewMode={viewMode} showGuide={!hidden.includes('guide')} chooserRef={chooser}
      onSelectFlow={id => open(old => ({ ...old, current: id }))} onRename={name => update(() => ({ name }))}
      onNewFlow={() => addFlow({ name: tx('WORKFLOW') + ' ' + (all.flows.length + 1), nodes: [], edges: [] })}
      onCopyFlow={copyFlow} onDropFlow={dropFlow} onToggleEnabled={enabled => update(() => ({ enabled }))}
      onRun={run} onTemplate={code => { const t = TEMPLATES.find(x => x[0] === code); if (t) edit(() => t[1]()); }}
      onReset={() => edit(() => ({ nodes: [], edges: [] }))} onUndo={() => step(true)} onRedo={() => step(false)}
      onExport={() => download('workflow.json', JSON.stringify(forExport(g), null, 1))} onImport={importJson}
      onViewChange={setViewMode} onAlign={alignNodes} />
    <div className="wf-palette" hidden={!blocks}>
      <input type="search" className="wf-find" value={find} placeholder={tx('SEARCH_NODES')} aria-label={tx('SEARCH_NODES')} onChange={e => setFind(e.target.value)} />
      {GROUPS.map(([group, types]) => {
        const hits = types.filter(t => !word || (T[t].title + ' ' + t).toLowerCase().includes(word));
        return !!hits.length && <div key={group} className="wf-cat"><span className="wf-group">{group}</span>
          {hits.map(type => <button type="button" draggable key={type} data-type={type} className="wf-pal" style={{ '--c': T[type].color }}
            onDragStart={e => e.dataTransfer.setData('text/plain', type)} onClick={() => addNode(type, ...freeSpot())}>{T[type].icon} {T[type].title}</button>)}
        </div>;
      })}
    </div>
    <Button className="wf-blocks" icon={I.menu} aria-expanded={blocks} onClick={() => setBlocks(!blocks)}>{tx('WORKFLOW_BLOCKS')}</Button>
    {viewMode === 'list' ? <WorkflowListView nodes={g.nodes} edges={g.edges} statusOf={statusOf} onCopy={copyNode} onRemove={remove} />
      : <WorkflowCanvas canvasRef={canvas} worldRef={world} g={g} zoom={zoom} wire={wire} files={files} link={link} statusOf={statusOf} targets={targets}
        onStartPan={startPan} onDropNode={e => { e.preventDefault(); const type = e.dataTransfer.getData('text/plain'); if (Object.hasOwn(T, type)) { const [x, y] = at(e); addNode(type, x - W / 2, y - 18); } }}
        onRemoveEdge={i => edit(f => ({ edges: f.edges.filter((_, k) => k !== i) }))} onRemoveNode={remove} onCopyNode={copyNode} onWire={startWire}
        onMove={startMove} onKey={nodeKey} onLink={toggleEdge} onFile={(id, f) => setFiles({ ...files, [id]: f })}
        onConfig={(id, k, v) => edit(f => ({ nodes: f.nodes.map(m => m.id === id ? { ...m, config: { ...m.config, [k]: v } } : m) }), id + ':' + k)}
        onZoomBy={zoomBy} onResetZoom={() => setZoom(1)} />}
    <WorkflowRunPanel msg={msg} empty={!g.nodes.length} server={server} runs={shown} nodes={g.nodes} job={job} onStop={stop} onCancel={job.cancel} />
  </div>;
}

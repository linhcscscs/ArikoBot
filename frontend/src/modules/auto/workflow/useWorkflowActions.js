/* Workflow run & JSON import handlers (extracted from WorkflowPage to keep page <= 180 lines). */
import { tx } from '../../../i18n/core.js';
import { flush } from '../../../lib/prefs.js';
import { api, toForm } from '../../../lib/api.js';
import { clean, compile, serverJob, uid } from '../../../lib/workflow.js';

export function useWorkflowActions({ g, server, s, common, skills, style, files, setFiles, setMsg, setStarting, save, poll, job, refreshVoices, remember, update }) {
  const runOnServer = async () => {
    const { refine_key, ...shared } = common();
    const compiled = serverJob(g, skills, shared, style);
    if (compiled?.error) return setMsg({ text: compiled.error });
    const bare = g.nodes.find(n => (n.type === 'source_link' || n.type === 'source_local') && !g.edges.some(e => e[1] === n.id) && !(n.config.url ?? n.config.path ?? '').trim());
    if (bare) return setMsg({ text: tx(bare.type === 'source_link' ? 'ENTER_LINK_SOURCE_NODE' : 'ENTER_PATH_SOURCE_NODE') });
    setStarting(true);
    try {
      save.current();
      if (!await flush()) return setMsg({ text: tx('WORKFLOW_NOT_SAVED_NOT_RUN') });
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

  const importJson = async e => {
    const f = e.target.files[0]; e.target.value = '';
    if (!f) return;
    let why = '';
    try {
      if (f.size > 1e6) throw new Error(why = tx('TOO_LARGE'));
      const data = JSON.parse(await f.text());
      if (!Array.isArray(data.nodes)) throw new Error(why = tx('MISSING_NODES'));
      const graph = clean(data);
      for (const n of graph.nodes) { if (n.type === 'http') n.config.local = false; if (n.type === 't_webhook') n.config.token = uid('', 16); }
      remember(); update(() => ({ ...graph, enabled: false })); setFiles({});
      setMsg({ ok: true, text: tx('IMPORTED_NODES_RESELECT_FILE_SOURCE_NODE', graph.nodes.length) });
    } catch { setMsg({ text: tx('INVALID_WORKFLOW_JSON_FILE') + (why && ` (${why})`) }); }
  };

  return { run, stop, importJson };
}

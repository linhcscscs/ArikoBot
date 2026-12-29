/* What the server did: one line per run, opened to show each block's result. */
import { tx, fromServer, named } from '../../../i18n/core.js';
import { T } from '../../../lib/workflow.js';

const MARK = { queued: '…', running: '…', ok: '✓', error: '✕', skipped: '–' };
const WHY = { manual: tx('MANUAL'), schedule: tx('SCHEDULED'), webhook: 'webhook', folder: tx('NEW_FILE'), channel: tx('CHANNEL_WATCH') };
const runError = r => {
  if (!r.error && !r.errorCode) return '';
  if (r.errorCode) {
    const text = fromServer(r.errorCode, r.errorArgs, r.error);
    return r.errorNode ? named(T[r.errorNode]?.title || r.errorNode, text) : text;
  }
  return fromServer(null, null, r.error);
};

export default function RunList({ runs, nodes, onStop }) {
  const title = id => { const n = nodes.find(n => n.id === id); return n ? `${T[n.type].icon} ${T[n.type].title}` : id; };
  return <div className="wf-runs" id="wf-runs">
    <h3>{tx('RUN_HISTORY')}</h3>
    {!runs.length && <p className="hint">{tx('NO_RUNS_YET')}</p>}
    {runs.map(r => { const err = runError(r); return <details key={r.id} className={'wf-run ' + r.status}>
      <summary>{MARK[r.status]} {new Date(r.started).toLocaleString(document.documentElement.lang || 'vi')} <span>{WHY[r.trigger]}</span>
        {(r.status === 'running' || r.status === 'queued') && <button type="button" className="btn" onClick={e => { e.preventDefault(); onStop(r.id); }}>{tx('STOP')}</button>}</summary>
      {err && <div className="res err">{err}</div>}
      {Object.entries(r.nodes || {}).map(([id, n]) => { const nErr = fromServer(n.errorCode, n.errorArgs, n.error); return <div key={id}>
        <p className="hint">{tx('ITEMS_S', MARK[n.status], title(id), n.items, (n.ms / 1000).toFixed(1), nErr ? ' · ' + nErr : '')}</p>
        {n.sample && n.sample !== '[]' && <pre translate="no">{n.sample}</pre>}
      </div>; })}
    </details>; })}
  </div>;
}

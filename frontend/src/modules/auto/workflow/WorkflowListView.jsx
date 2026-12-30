/* Linear list view of workflow nodes (toggled from WorkflowToolbar). */
import { tx } from '../../../i18n/core.js';
import { T } from '../../../lib/workflow.js';
import { Button, Empty, StatusBadge } from '../../../components/ui.jsx';
import { I } from '../../../shell/Icon.jsx';

const TONE = { ok: 'ok', error: 'err', running: 'run', queued: 'run' };

export default function WorkflowListView({ nodes, edges, statusOf, onCopy, onRemove }) {
  const ordered = [...nodes].sort((a, b) => a.x - b.x || a.y - b.y);
  const nextOf = id => edges.filter(e => e[0] === id).map(e => nodes.find(n => n.id === e[1])).filter(Boolean);
  if (!ordered.length) return <div className="wf-listview"><Empty>{tx('DRAG_BLOCKS_FROM_TOP_BAR_ONTO')}</Empty></div>;
  return <div className="wf-listview">
    {ordered.map((n, i) => {
      const t = T[n.type], st = statusOf(n.id), next = nextOf(n.id);
      return <div className="card wf-list-row" key={n.id} style={{ borderLeft: `4px solid ${t.color}` }}>
        <div className="wf-list-main">
          <b>{i + 1}. {t.title}</b>
          {st && st.status !== 'skipped' && <StatusBadge tone={TONE[st.status] || 'neutral'}>{st.status === 'error' ? tx('ERROR') : st.status === 'ok' ? `✓ ${st.items}` : '…'}</StatusBadge>}
          {next.length > 0 && <span className="hint">→ {next.map(m => T[m.type].title).join(', ')}</span>}
        </div>
        <div className="wf-list-acts">
          <Button size="sm" icon={I.copy} title={tx('DUPLICATE_NODE')} aria-label={tx('DUPLICATE_NODE') + ' ' + t.title} onClick={() => onCopy(n.id)} />
          <Button size="sm" variant="danger" icon={I.trash} title={tx('DELETE_NODE')} aria-label={tx('DELETE_NODE') + ' ' + t.title} onClick={() => onRemove(n.id)} />
        </div>
      </div>;
    })}
  </div>;
}

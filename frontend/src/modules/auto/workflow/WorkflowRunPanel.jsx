/* Workflow bottom-right run & status dock: shows errors, hints, server run history or local job progress. */
import { tx } from '../../../i18n/core.js';
import { Button, ErrorBanner } from '../../../components/ui.jsx';
import { JobResult } from '../../../components/job.jsx';
import { I } from '../../../shell/Icon.jsx';
import RunList from './RunList.jsx';

export default function WorkflowRunPanel({ msg, empty, server, runs, nodes, job, onStop, onCancel }) {
  return <div className="wf-dock">
    {msg && !msg.ok && <ErrorBanner error={msg.text} />}
    {msg && msg.ok && <div className="res ok" role="status">{msg.text}</div>}
    {empty && <p className="res hint">{tx('DRAG_BLOCKS_FROM_TOP_BAR_ONTO')}</p>}
    {server && <p className="res hint">{tx('WORKFLOW_RUNS_SERVER_EVEN_BROWSER_CLOSED')}</p>}
    {server ? <RunList runs={runs} nodes={nodes} onStop={onStop} /> : <>
      <JobResult state={job.state} />
      {job.busy && onCancel && <div className="actions"><Button variant="danger" size="sm" icon={I.stop} onClick={onCancel}>{tx('CANCEL')}</Button></div>}
    </>}
  </div>;
}

/* Workflow top toolbar: flow selector, run/undo/import/export, Canvas/List view switch, and Align. */
import { tx } from '../../../i18n/core.js';
import { TEMPLATES } from '../../../lib/workflow.js';
import { Button, StatusBadge } from '../../../components/ui.jsx';
import { I } from '../../../shell/Icon.jsx';
import GuideLink from '../../home/guide/GuideLink.jsx';

export default function WorkflowToolbar({
  all, g, listening, busy, canRun, canUndo, canRedo, viewMode, showGuide, chooserRef,
  onSelectFlow, onRename, onNewFlow, onCopyFlow, onDropFlow, onToggleEnabled,
  onRun, onTemplate, onReset, onUndo, onRedo, onExport, onImport, onViewChange, onAlign,
}) {
  return <div className="wf-top">
    <div className="wf-bar">
      <select id="wf-list" aria-label={tx('WORKFLOW')} value={g.id} onChange={e => onSelectFlow(e.target.value)}>
        {all.flows.map(f => <option key={f.id} value={f.id} translate="no">{f.enabled ? '● ' : ''}{f.name}</option>)}
      </select>
      <input type="text" id="wf-name" value={g.name} maxLength="80" aria-label={tx('WORKFLOW_NAME')} onChange={e => onRename(e.target.value)} />
      <Button id="wf-new" icon={I.plus} title={tx('NEW')} aria-label={tx('NEW')} onClick={onNewFlow} />
      <Button icon={I.copy} title={tx('DUPLICATE')} aria-label={tx('DUPLICATE')} onClick={onCopyFlow} />
      <Button icon={I.trash} title={tx('DELETE_WORKFLOW')} aria-label={tx('DELETE_WORKFLOW')} onClick={onDropFlow} />
      {listening && <label className="chk">{tx('TRIGGERS_ON', <input type="checkbox" id="wf-enabled" checked={g.enabled} onChange={e => onToggleEnabled(e.target.checked)} />)}</label>}
    </div>
    <div className="wf-bar">
      <Button variant="accent" id="wf-run" icon={I.play} disabled={!canRun} busy={busy} onClick={onRun}>{tx('RUN_WORKFLOW')}</Button>
      <StatusBadge tone={busy ? 'run' : 'neutral'}>{busy ? tx('RUNNING') : tx('READY')}</StatusBadge>
      <select id="wf-template" value="" title={tx('TEMPLATE')} aria-label={tx('TEMPLATE')} onChange={e => { if (e.target.value) onTemplate(e.target.value); }}>
        <option value="">{tx('TEMPLATE')}</option>
        {TEMPLATES.map(([code]) => <option key={code} value={code}>{tx(code)}</option>)}
      </select>
      <Button title={tx('DELETE_ALL')} aria-label={tx('DELETE_ALL')} icon={I.close} onClick={onReset} />
      <Button id="wf-undo" title={tx('UNDO') + ' (Ctrl+Z)'} aria-label={tx('UNDO')} disabled={!canUndo} onClick={onUndo}>↶</Button>
      <Button id="wf-redo" title={tx('REDO') + ' (Ctrl+Y)'} aria-label={tx('REDO')} disabled={!canRedo} onClick={onRedo}>↷</Button>
      <Button icon={I.download} title={tx('EXPORT_JSON')} aria-label={tx('EXPORT_JSON')} onClick={onExport} />
      <Button id="wf-import" icon={I.upload} title={tx('IMPORT_JSON_2', '')} aria-label={tx('IMPORT_JSON_2', '')} onClick={() => chooserRef.current?.click()} />
      <input type="file" ref={chooserRef} accept=".json,application/json" hidden onChange={onImport} />
      <div className="seg-group" role="group" aria-label={tx('VIEW')}>
        <button type="button" id="wf-view-canvas" className={'seg-btn' + (viewMode === 'canvas' ? ' on' : '')} aria-pressed={viewMode === 'canvas'} onClick={() => onViewChange('canvas')}>{tx('WF_VIEW_CANVAS')}</button>
        <button type="button" id="wf-view-list" className={'seg-btn' + (viewMode === 'list' ? ' on' : '')} aria-pressed={viewMode === 'list'} onClick={() => onViewChange('list')}>{tx('WF_VIEW_LIST')}</button>
      </div>
      {viewMode === 'canvas' && <Button id="wf-align" size="sm" onClick={onAlign} disabled={!g.nodes.length}>{tx('WF_ALIGN')}</Button>}
      {showGuide && <GuideLink page="workflow" />}
    </div>
  </div>;
}

import { tx, fromServer } from '../../../i18n/core.js';
import { useId } from 'react';
import { needs, needsFor, missing, useModules, isCloneEngine } from '../../../lib/needs.js';
import { useApp } from '../../../state/AppContext.jsx';
import { T, W, maxText } from '../../../lib/workflow.js';
import { useEngine, voiceOptions, voiceLabel } from '../../../lib/changer.js';
import { Select, Text, Area, Check, SkillSelect, withCurrent } from '../../../components/ui.jsx';
import { useComposeMeta, templateLabel, sizeLabel, parseJsonObject } from '../../../lib/compose.js';

/* under the engine list: one line, only while XTTS is not on the machine (the download itself opens when XTTS is chosen) */
function XttsNote() {
  const lack = missing(['xtts'], useModules())[0];
  return lack ? <p className="hint" data-need-note="xtts">{tx('WF_XTTS_NEEDED', fromServer(lack.module.nameCode, null, lack.module.name), tx('SYSTEM') + ' › ' + tx('SY_FEATURES'))}</p> : null;
}

/* the compose selects read their lists from GET /api/compose/templates (shared session cache, lib/compose.js);
   withCurrent keeps a saved value visible even while the list is still loading or no longer offers it */
function ComposeSelect({ kind, config, value, onChange, id }) {
  const [cm] = useComposeMeta(true);
  const m = cm.meta;
  if (kind === 'compose_template') return <>
    <Select id={id} value={value} onChange={onChange} options={withCurrent([['', tx('COMPOSE_CUSTOM_HTML')], ...(m?.templates || []).map(t => [t.id, templateLabel(t.id)])], value, templateLabel(value))} />
    {!!value && !!(config.html || '').trim() && <p className="hint">{tx('COMPOSE_HTML_OVERRIDES_TPL')}</p>}</>;
  if (kind === 'compose_size') return <Select id={id} value={value} onChange={onChange} options={withCurrent((m?.sizes || []).map(s => [s, sizeLabel(s)]), value, sizeLabel(value))} />;
  return <Select id={id} value={value} onChange={onChange} options={withCurrent((m?.fps || []).map(f => [String(f), String(f)]), value)} />;
}

function NodeField({ node, field: f, fileName, onConfig, onFile }) {
  const { voices } = useApp();
  const [engine] = useEngine(f.kind === 'voicefx');
  const value = node.config[f.k];
  const change = v => onConfig(f.k, v);
  const id = useId();
  const label = f.label && <label className="f" htmlFor={id}>{f.label}</label>;
  switch (f.kind) {
    case 'select': return <>{label}<Select id={id} value={value} onChange={x => needsFor(x, () => change(x))} options={f.opts} />{f.opts.some(o => String(o[0]).startsWith('xtts')) && <XttsNote />}</>;
    case 'text': return <>{label}<Text id={id} value={value} onChange={change} placeholder={f.ph} maxLength={maxText(node.type, f.kind, f.k)} />{f.hint && <p className="hint">{f.hint}</p>}</>;
    case 'area': return <>{label}<Area id={id} value={value} onChange={change} rows={f.rows || '3'} placeholder={f.ph} maxLength={maxText(node.type, f.kind, f.k)} />
      {f.hint && <p className="hint">{f.hint}</p>}
      {f.check === 'json' && String(value || '').trim() !== '' && !parseJsonObject(value).ok && <p className="hint err" role="alert">{tx('COMPOSE_DATA_INVALID')}</p>}</>;
    case 'compose_template': case 'compose_size': case 'compose_fps': return <>{label}<ComposeSelect kind={f.kind} config={node.config} value={value} onChange={change} id={id} /></>;
    case 'color': return <>{label}<Text id={id} type="color" value={value} onChange={change} /></>;
    case 'file': return <>{label}<input id={id} type="file" accept="video/*,audio/*" onChange={e => onFile(e.target.files[0])} />{fileName && <p className="hint">{tx('SELECTED', fileName)}</p>}</>;
    case 'bool': return <Check small checked={value} onChange={change}>{f.label}</Check>;
    case 'checks': return <><label className="f" id={id}>{f.label}</label><div className="checks" role="group" aria-labelledby={id}>{f.opts.map(o => <Check small key={o} checked={value.includes(o)}
      onChange={on => change(on ? [...value, o] : value.filter(x => x !== o))}>{f.prefix ?? '.'}{o}</Check>)}</div></>;
    case 'voicefx': return <>{label}<Select id={id} value={value} onChange={change} options={withCurrent([['', tx('NONE')], ...voiceOptions(engine)], value, voiceLabel(value))} /></>;
    case 'hook': return <>{label}<input id={id} type="text" readOnly value={`${location.origin}/api/hooks/${value}`} onFocus={e => e.target.select()} />
      <p className="hint">{tx('CALL_GET_POST_JSON_WHILE_WORKFLOW')}</p></>;
    case 'voices': return <>{label}<Select id={id} value={value} onChange={x => x ? needs(isCloneEngine(node.config.tts) ? node.config.tts : 'xtts', () => change(x)) : change(x)} options={[['', tx('NONE')], ...voices.profiles.map(p => [p.name, tx('MIN', p.name, p.minutes)])]} /></>;
    // '*' = not chosen by hand: follow the default of the "agent" place
    case 'skill': return <>{label}<SkillSelect id={id} role="agent" value={value === '*' ? undefined : value} onChange={change} /></>;
    default: return null;
  }
}

export default function WorkflowNode({ node, index, fileName, status, linking, targets, onRemove, onCopy, onWire, onMove, onKey, onLink, onConfig, onFile }) {
  const t = T[node.type], fields = t.fields.filter(f => !f.when || f.when(node.config));
  /* keys act on the block itself, never while typing in one of its boxes; Esc in a box goes back to the block. A block the keys come to is scrolled
     all into view: the browser leaves one that is partly in view where it is, its ring cut by the edge */
  return <div className={'wf-node' + (status ? ' ' + status.status : '') + (linking ? ' linking' : '')} data-id={node.id} style={{ left: node.x, top: node.y, width: W, '--c': t.color }}
    tabIndex="0" role="group" aria-label={tx('WF_BLOCK_KEYS', t.title + ' ' + index)}
    onKeyDown={e => { if (e.target === e.currentTarget) onKey(e, node.id); else if (e.key === 'Escape') e.currentTarget.focus(); }}
    onFocus={e => e.target === e.currentTarget && e.target.matches(':focus-visible') && e.target.scrollIntoView({ block: 'nearest', inline: 'nearest' })}>
    {!!t.ins && <i className="port in" data-node={node.id} title={tx('INPUT')} />}
    {t.outs === 1 && <i className="port out" data-node={node.id} title={tx('DRAG_FROM_HERE_TO_CONNECT')} onPointerDown={e => onWire(e, node.id, 0)} />}
    {t.outs === 2 && <><i className="port out" data-node={node.id} title={tx('TRUE')} onPointerDown={e => onWire(e, node.id, 0)} />
      <i className="port out no" data-node={node.id} title={tx('FALSE')} onPointerDown={e => onWire(e, node.id, 1)} /></>}
    <div className="wf-head" onPointerDown={e => { if (!e.target.closest('button')) onMove(e, node.id); }}>
      <span>{t.icon} {t.title}</span>
      <span className="wf-acts">{status && status.status !== 'skipped' && <b className="wf-count" title={status.error || ''}>{status.status === 'error' ? '✕' : status.status === 'running' ? '…' : '✓ ' + status.items}</b>}
        <button type="button" className="wf-x" title={tx('DUPLICATE_NODE')} aria-label={tx('DUPLICATE_NODE') + ' ' + t.title + ' ' + index} onClick={() => onCopy(node.id)}>⧉</button>
        <button type="button" className="wf-x wf-del" title={tx('DELETE_NODE')} aria-label={tx('DELETE_NODE') + ' ' + t.title + ' ' + index} onClick={() => onRemove(node.id)}>×</button></span></div>
    <div className="wf-body">{fields.length ? fields.map(f => <NodeField key={f.k} node={node} field={f} fileName={fileName} onConfig={onConfig} onFile={onFile} />)
      : <p className="hint" style={{ margin: 0 }}>{tx('NO_OPTIONS')}</p>}
      {!!targets.length && <Select className="wf-link" value="" aria-label={tx('WF_CONNECT_TO') + ' ' + t.title + ' ' + index} onChange={v => { const [b, side] = v.split(' '); onLink(node.id, b, +side); }}
        options={[['', tx('WF_CONNECT_TO')], ...targets]} />}</div>
  </div>;
}

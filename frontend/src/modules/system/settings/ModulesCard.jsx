/* Download or delete the optional parts, and quit the app (the web version has no console window to close). */
import { tx, fromServer, named, sentence, sentences } from '../../../i18n/core.js';
import { useCallback, useEffect, useState } from 'react';
import { useApp } from '../../../context.jsx';
import { api } from '../../../lib/api.js';
import { Card, Check, PathInput } from '../../../components/ui.jsx';
import { useJob, JobStatus } from '../../../components/job.jsx';
import { changed } from '../../../lib/needs.js';

export const partName = m => fromServer(m.nameCode, null, m.name);

/* GET /api/modules with removing (and the "freed N MB" it reports) for this card and the feature tree (FeaturesCard) */
export function useParts(active) {
  const { setup } = useApp();
  const [list, setList] = useState(null);
  const [error, setError] = useState('');
  const [removing, setRemoving] = useState(false);
  const [freed, setFreed] = useState(null); // MB the last download or removal from this card freed
  const job = useJob();
  const load = useCallback(() => api('/api/modules').then(x => { setList(x); setError(''); return x; }).catch(e => { setError(e.message); return null; }), []);
  useEffect(() => { if (active && setup.ready) load(); }, [active, setup.ready, load]);
  // a download from the need dialog or the other card
  useEffect(() => { if (!active || !setup.ready) return; window.addEventListener('vt-modules', load); return () => window.removeEventListener('vt-modules', load); }, [active, setup.ready, load]);
  // changed(): the page gates and option notes ask again
  const after = async id => { const x = await load(); setFreed(x?.find(m => m.id === id)?.freed ?? null); changed(); return x; };
  const add = (m, agree) => { setRemoving(false); setFreed(null); job.run(() => api('/api/modules', { body: { id: m.id, agree } })).then(j => j && after(m.id)); };
  const remove = async (m, asked) => {
    if (!asked && !confirm(tx('DELETE_ALONG_DOWNLOADED_MODEL_WILL_NEED', partName(m)))) return;
    setRemoving(true); setFreed(null);
    if (!await job.run(() => api('/api/modules/' + m.id, { method: 'DELETE' }))) return;
    const x = await after(m.id);
    // a part it ran on that nothing installed needs now is offered, never removed unasked
    const left = (m.requires || []).map(r => x?.find(p => p.id === r)).find(p => p?.installed && p.removable && !x.some(o => o.installed && o.requires?.includes(p.id)));
    if (left && confirm(tx('SY_ALSO_REMOVE_UNUSED', partName(left)))) remove(left, true);
  };
  return { list, error, load, job, removing, freed, add, remove };
}

/* files a removal or update could not delete: full path, open its folder, try again; a line goes once its file is gone */
export function Leftovers({ parts }) {
  const paths = [...new Set((parts.list || []).flatMap(m => m.leftovers || []))];
  if (!paths.length) return null;
  const open = path => api('/api/modules/cleanup/open', { body: { path } }).catch(e => alert(e.message));
  const retry = () => api('/api/modules/cleanup', { body: { path: '' } }).then(parts.load).catch(e => alert(e.message));
  return <div className="res err sy-left" id="parts-leftovers">
    <b>{tx('SY_DELETE_BY_HAND')}</b>
    <p className="hint">{tx('SY_DELETE_BY_HAND_ABOUT')}</p>
    {paths.map(p => <div className="pathrow" key={p}><code className="sy-path">{p}</code><button type="button" className="pick" onClick={() => open(p)}>{tx('SY_OPEN_FOLDER')}</button></div>)}
    <button type="button" className="pick" id="parts-retry" onClick={retry}>{tx('SY_TRY_DELETE_AGAIN')}</button>
  </div>;
}

/* the line under a finished download or removal */
export function PartsDone({ parts }) {
  return <JobStatus state={parts.job.state}>{() => <div className="res ok">{parts.removing ? tx('DELETED') : tx('INSTALLED_READY_USE_NEXT_RUN')}
    {parts.freed > 0 || (parts.removing && parts.freed != null) ? <> <span id="parts-freed">{tx('SY_FREED_MB', parts.freed)}</span></> : null}</div>}</JobStatus>;
}

/* offline pack: export an installed part (its wheels and models) to a .zip, or install a part from one without the network */
function OfflinePack({ parts, agreed }) {
  const job = useJob();
  const [path, setPath] = useState('');
  const [importing, setImporting] = useState(false);
  const exportPack = m => { setImporting(false); job.run(() => api('/api/modules/pack', { body: { id: m.id } })); };
  // a pack made here installs at once; any other one: the server's warning, and only an explicit OK sends trust (Cancel or Esc keeps the refusal)
  const unpack = trust => api('/api/modules/unpack', { body: { path: path.trim(), agree: agreed, trust } });
  const importPack = () => {
    setImporting(true);
    job.run(() => unpack(false).catch(e => { if (e.code !== 'PACK_NOT_MADE_HERE' || !confirm(e.message + '\n\n' + tx('SY_INSTALL_PACK_ANYWAY'))) throw e; return unpack(true); })).then(j => j && changed());
  };
  const ready = (parts.list || []).filter(m => m.installed && m.packable);
  return <div id="offline-pack">
    <b style={{ display: 'block', marginTop: 14 }}>{tx('SY_OFFLINE_PACK')}</b>
    <p className="hint">{tx('SY_OFFLINE_PACK_ABOUT')}</p>
    {ready.length > 0 && <div className="checks" style={{ marginTop: 8 }}>{ready.map(m => <button type="button" className="pick" key={m.id} data-pack={m.id} disabled={job.busy || parts.job.busy} onClick={() => exportPack(m)}>{tx('SY_EXPORT_PACK', partName(m))}</button>)}</div>}
    <label className="f" htmlFor="pack-path" style={{ marginTop: 12 }}>{tx('SY_IMPORT_PACK_FROM_FILE')}</label>
    <PathInput id="pack-path" value={path} onChange={setPath} placeholder="D:\videotranslator-pack-….zip" />
    <button type="button" className="pick" id="pack-import" style={{ marginTop: 8 }} disabled={job.busy || parts.job.busy || !path.trim()} onClick={importPack}>{tx('SY_INSTALL_FROM_PACK')}</button>
    <JobStatus state={job.state}>{j => <div className="res ok">{importing ? tx('INSTALLED_READY_USE_NEXT_RUN') : <>{fromServer(j.stepCode, j.stepArgs, j.step)}{j.exported?.map(p => <span key={p}><br />{tx('SY_PACK_SAVED', p)}</span>)}</>}</div>}</JobStatus>
  </div>;
}

export default function ModulesCard({ active }) {
  const parts = useParts(active), { list, error, job } = parts;
  const [agreed, setAgreed] = useState(false);
  const [quit, setQuit] = useState(false);
  const [quitError, setQuitError] = useState('');
  const stop = async () => {
    if (!confirm(tx('SHUT_DOWN_AGENT_WORKFLOW_RUNNING_JOBS'))) return;
    try { await api('/api/quit', { body: { id: '' } }); setQuit(true); } catch (e) { setQuitError(e.message); }
  };

  return <Card title={tx('COMPONENTS')} id="modules">
    {!list && !error && <p className="hint">{tx('CHECKING')}</p>}
    {(error || quitError) && <p className="hint" role="alert" style={{ color: 'var(--err)' }}>{error || quitError}</p>}
    {list?.map(m => { const about = fromServer(m.aboutCode, null, m.about), license = fromServer(m.licenseCode, null, m.license); return <div className="voice-item feat" key={m.id}>
      <b>{partName(m)}</b>
      <span className="hint">{sentences(about, m.installed && m.disk > 0 && sentence(tx('SY_DISK_MB', m.disk)))}{!m.installed && license && <> <span>{license}</span> <Check small checked={agreed} onChange={setAgreed} aria-label={named(tx('I_AGREE'), partName(m))}>{tx('I_AGREE')}</Check></>}</span>
      {m.installed ? <span><span className="ok">{tx('AVAILABLE')}</span>{m.removable && <> <button type="button" className="pick" data-remove={m.id} aria-label={named(tx('DELETE'), partName(m))} disabled={job.busy} onClick={() => parts.remove(m)}>{tx('DELETE')}</button></>}</span>
        : <button type="button" className="pick" data-module={m.id} aria-label={named(tx('DOWNLOAD'), partName(m))} disabled={job.busy || (m.license && !agreed)} onClick={() => parts.add(m, agreed)}>{tx('DOWNLOAD')}</button>}
    </div>; })}
    <PartsDone parts={parts} />
    <Leftovers parts={parts} />
    <OfflinePack parts={parts} agreed={agreed} />
    <p className="hint">{tx('DOWNLOADING_REQUIRES_NETWORK_CONNECTION_SEPARATE_WINDOW')}</p>
    <button type="button" className="btn" id="quit" onClick={stop}>{tx('QUIT_APP')}</button>
    {quit && <p className="hint" role="status">{tx('SHUT_DOWN_CAN_CLOSE_TAB')}</p>}
  </Card>;
}

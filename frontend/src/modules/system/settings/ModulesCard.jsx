/* Download or delete the optional parts, and quit the app (the web version has no console window to close). */
import { tx, fromServer, named, sentence, sentences } from '../../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../../state/AppContext.jsx';
import { useAsyncList } from '../../../hooks/useAsyncList.js';
import { api } from '../../../lib/api.js';
import { Card, Check, PathInput, Button, ErrorBanner, StatusBadge } from '../../../components/ui.jsx';
import { useJob, JobStatus } from '../../../components/job.jsx';
import { changed } from '../../../lib/needs.js';

export const partName = m => fromServer(m.nameCode, null, m.name);

/* GET /api/modules with removing (and the "freed N MB" it reports) for this card and the feature tree (FeaturesCard) */
export function useParts(active) {
  const { setup } = useApp();
  const { items: list, error, reload: load } = useAsyncList('/api/modules', { active, ready: setup.ready, eventName: 'vt-modules' }); // a download from the need dialog or the other card
  const [removing, setRemoving] = useState(false);
  const [freed, setFreed] = useState(null); // MB the last download or removal from this card freed
  const job = useJob();
  const ended = useRef(null); // the part whose download or removal just finished: what it gave is read from the list that comes next
  // changed(): the page gates and option notes ask again
  const after = id => { ended.current = { id }; changed(); };
  useEffect(() => {
    const asked = ended.current;
    if (!list || !asked) return;
    ended.current = null;
    setFreed(list.find(m => m.id === asked.id)?.freed ?? null);
    if (!asked.requires) return;
    // a part it ran on that nothing installed needs now is offered, never removed unasked
    const left = asked.requires.map(r => list.find(p => p.id === r)).find(p => p?.installed && p.removable && !list.some(o => o.installed && o.requires?.includes(p.id)));
    if (left && confirm(tx('SY_ALSO_REMOVE_UNUSED', partName(left)))) remove(left, true);
  }, [list]); // eslint-disable-line react-hooks/exhaustive-deps
  const add = (m, agree) => { setRemoving(false); setFreed(null); job.run(() => api('/api/modules', { body: { id: m.id, agree } })).then(j => j && after(m.id)); };
  const remove = async (m, asked) => {
    if (!asked && !confirm(tx('DELETE_ALONG_DOWNLOADED_MODEL_WILL_NEED', partName(m)))) return;
    setRemoving(true); setFreed(null);
    if (!await job.run(() => api('/api/modules/' + m.id, { method: 'DELETE' }))) return;
    ended.current = { id: m.id, requires: m.requires || [] };
    changed();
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
    {ready.length > 0 && <div className="checks" style={{ marginTop: 8 }}>{ready.map(m => <Button size="sm" key={m.id} data-pack={m.id} disabled={job.busy || parts.job.busy} onClick={() => exportPack(m)}>{tx('SY_EXPORT_PACK', partName(m))}</Button>)}</div>}
    <label className="f" htmlFor="pack-path" style={{ marginTop: 12 }}>{tx('SY_IMPORT_PACK_FROM_FILE')}</label>
    <PathInput id="pack-path" value={path} onChange={setPath} placeholder="D:\videotranslator-pack-….zip" />
    <Button size="sm" id="pack-import" style={{ marginTop: 8 }} disabled={job.busy || parts.job.busy || !path.trim()} onClick={importPack}>{tx('SY_INSTALL_FROM_PACK')}</Button>
    <JobStatus state={job.state}>{j => <div className="res ok">{importing ? tx('INSTALLED_READY_USE_NEXT_RUN') : <>{fromServer(j.stepCode, j.stepArgs, j.step)}{j.exported?.map(p => <span key={p}><br />{tx('SY_PACK_SAVED', p)}</span>)}</>}</div>}</JobStatus>
  </div>;
}

const RUST_PACKAGES = [
  { id: 'rust', name: 'SY_RUST_MOD_RUST', about: 'SY_RUST_MOD_RUST_ABOUT' },
  { id: 'native', name: 'SY_RUST_MOD_NATIVE', about: 'SY_RUST_MOD_NATIVE_ABOUT' },
  { id: 'voice', name: 'SY_RUST_MOD_VOICE', about: 'SY_RUST_MOD_VOICE_ABOUT' },
  { id: 'capture', name: 'SY_RUST_MOD_CAPTURE', about: 'SY_RUST_MOD_CAPTURE_ABOUT' },
];

export function RustModulesSection({ updateState, onAdd, busy }) {
  const mods = updateState?.modules || [];
  const byId = Object.fromEntries(mods.map(m => [m.id, m]));
  if (!RUST_PACKAGES.some(p => byId[p.id])) return null;
  return <div id="rust-modules" style={{ marginTop: 14 }}>
    <b style={{ display: 'block', marginBottom: 6 }}>{tx('SY_RUST_MODULES')}</b>
    {RUST_PACKAGES.map(p => {
      const m = byId[p.id];
      if (!m) return null;
      const mb = m.size > 0 ? Math.max(1, Math.round(m.size / 1e6)) : 0;
      const label = tx(p.name);
      return <div className="voice-item feat" key={p.id} data-rust-module={p.id}>
        <b>{label}</b>
        <span className="hint">{sentences(tx(p.about), mb > 0 && sentence(tx('SY_DISK_MB', mb)))}</span>
        {m.installed ? <StatusBadge tone="ok">{tx('AVAILABLE')}</StatusBadge>
          : m.update ? <StatusBadge tone="run">{tx('SY_RUST_QUEUED')}</StatusBadge>
          : m.optional ? <Button size="sm" data-rust-add={p.id} aria-label={named(tx('DOWNLOAD'), label)} disabled={busy} onClick={() => onAdd(p.id)}>{tx('DOWNLOAD')}</Button>
          : <StatusBadge tone="warn">{tx('SY_RUST_NOT_INSTALLED')}</StatusBadge>}
      </div>;
    })}
  </div>;
}

export default function ModulesCard({ active }) {
  const parts = useParts(active), { list, error, job } = parts;
  const [agreed, setAgreed] = useState(false);
  const [quit, setQuit] = useState(false);
  const [quitError, setQuitError] = useState('');
  const [upd, setUpd] = useState(null);
  const [addingRust, setAddingRust] = useState(false);

  useEffect(() => {
    if (!active) return;
    let alive = true;
    api('/api/update').then(d => { if (alive) setUpd(d); }).catch(() => {});
    return () => { alive = false; };
  }, [active]);

  const addRust = async id => {
    setAddingRust(true);
    try { const next = await api('/api/update', { body: { do: 'add', id } }); setUpd(next); }
    catch (e) { setQuitError(e.message); }
    finally { setAddingRust(false); }
  };

  const stop = async () => {
    if (!confirm(tx('SHUT_DOWN_AGENT_WORKFLOW_RUNNING_JOBS'))) return;
    try { await api('/api/quit', { body: { id: '' } }); setQuit(true); } catch (e) { setQuitError(e.message); }
  };

  return <Card title={tx('COMPONENTS')} id="modules">
    {!list && !error && <p className="hint" role="status">{tx('CHECKING')}</p>}
    <ErrorBanner error={error || quitError} onRetry={error ? parts.load : undefined} />
    {list?.map(m => { const about = fromServer(m.aboutCode, null, m.about), license = fromServer(m.licenseCode, null, m.license); return <div className="voice-item feat" key={m.id}>
      <b>{partName(m)}</b>
      <span className="hint">{sentences(about, m.installed && m.disk > 0 && sentence(tx('SY_DISK_MB', m.disk)))}{!m.installed && license && <> <span>{license}</span> <Check small checked={agreed} onChange={setAgreed} aria-label={named(tx('I_AGREE'), partName(m))}>{tx('I_AGREE')}</Check></>}</span>
      {m.installed ? <span><StatusBadge tone="ok">{tx('AVAILABLE')}</StatusBadge>{m.removable && <> <Button size="sm" variant="danger" data-remove={m.id} aria-label={named(tx('DELETE'), partName(m))} disabled={job.busy} onClick={() => parts.remove(m)}>{tx('DELETE')}</Button></>}</span>
        : <Button size="sm" data-module={m.id} aria-label={named(tx('DOWNLOAD'), partName(m))} disabled={job.busy || (m.license && !agreed)} onClick={() => parts.add(m, agreed)}>{tx('DOWNLOAD')}</Button>}
    </div>; })}
    <RustModulesSection updateState={upd} onAdd={addRust} busy={addingRust || job.busy} />
    <PartsDone parts={parts} />
    <Leftovers parts={parts} />
    <OfflinePack parts={parts} agreed={agreed} />
    <p className="hint">{tx('DOWNLOADING_REQUIRES_NETWORK_CONNECTION_SEPARATE_WINDOW')}</p>
    <Button id="quit" onClick={stop}>{tx('QUIT_APP')}</Button>
    {quit && <p className="hint" role="status">{tx('SHUT_DOWN_CAN_CLOSE_TAB')}</p>}
  </Card>;
}

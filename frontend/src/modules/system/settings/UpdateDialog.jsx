/* The update table: every module of the new release beside what is installed. Opens after a manual check, or by itself after a periodic one. */
import { tx, fromServer } from '../../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { api } from '../../../lib/api.js';
import { useDialog } from '../../../lib/dialog.js';
import Mascot from '../../../components/Mascot.jsx';

const NAMES = { app: tx('APPLICATION'), ui: tx('INTERFACE'), runtime: tx('PYTHON_AND_LIBRARIES'), desktop: tx('SEPARATE_WINDOW'), gpu: tx('NVIDIA_LIBRARIES'), voice: tx('VOICE_CHANGER'), native: tx('RUST_INTERFACE_EXPERIMENTAL') };
const mb = bytes => Math.ceil(bytes / 1048576) + ' MB';
const status = m => !m.installed ? (m.update ? tx('NEW_PART_NEEDS_DOWNLOAD') : tx('NOT_INSTALLED_SKIPPED')) : !m.update ? tx('ALREADY_UP_TO_DATE') : m.same ? tx('RE_DOWNLOAD_GOES_PYTHON_LIBRARIES') : tx('UPDATE_AVAILABLE_2');

export default function UpdateDialog({ found }) {
  const [u, setU] = useState(null); // null = closed
  const [days, setDays] = useState('1');
  const [error, setError] = useState('');
  const seen = useRef(null); // the check already shown: closing keeps it closed until the next one

  useEffect(() => {
    const open = e => { setU(e.detail); setError(''); };
    window.addEventListener('vt-update', open);
    return () => window.removeEventListener('vt-update', open);
  }, []);
  useEffect(() => {
    if (found?.prompt && seen.current !== found.checkedAt) { seen.current = found.checkedAt; setU(found); }
  }, [found]);
  useEffect(() => {
    if (u?.state !== 'downloading') return;
    let live = true; // an answer arriving after "Later" must not reopen the dialog
    const t = setInterval(() => api('/api/update').then(x => { if (live) setU(x); }).catch(e => setError(e.message)), 1000);
    return () => { live = false; clearInterval(t); };
  }, [u?.state]);
  const box = useDialog(!!u, () => { seen.current = u.checkedAt; setU(null); });
  if (!u) return null;

  const call = options => api('/api/update', options).then(x => { setU(x); setError(''); window.dispatchEvent(new Event('vt-update-saved')); return x; });
  const run = body => call({ body }).catch(e => setError(e.message));
  const close = () => { seen.current = u.checkedAt; setU(null); };
  const apply = () => { if (confirm(tx('UPDATE_NOW_APP_WILL_CLOSE_REPLACE'))) run({ do: 'apply' }); };

  const msg = fromServer(u.messageCode, u.messageArgs, u.message);
  return <div className="dlg" ref={box} role="dialog" aria-modal="true" aria-labelledby="up-title" id="up-dialog"><div className="card">
    <Mascot className="aside" motion={u.state === 'downloading' ? 'download' : u.state === 'ready' ? 'success' : 'surprised'} size={52} />
    <h3 id="up-title">{u.current === u.latest ? tx('PARTS_OF_VERSION', u.latest) : tx('UPDATE_AVAILABLE_3', u.latest)}</h3>
    <p className="hint">{tx('USING_RELEASED', u.current, new Date(u.released).toLocaleDateString(document.documentElement.lang || 'vi'))}</p>
    <table className="lt"><thead><tr><th>Module</th><th>{tx('SIZE')}</th><th>{tx('STATUS')}</th></tr></thead>
      <tbody>{u.modules.map(m => <tr key={m.id} data-module={m.id}>
        <td>{NAMES[m.id] || m.id}</td><td>{mb(m.size)}</td><td className={m.update ? 'warn' : ''}>{status(m)}{m.optional && !m.installed && !m.update && u.state !== 'downloading' &&
          <> <button type="button" className="pick" data-add={m.id} aria-label={tx('ADD') + ' ' + (NAMES[m.id] || m.id)} onClick={() => run({ do: 'add', id: m.id })}>{tx('ADD')}</button></>}</td></tr>)}</tbody></table>
    <p>{u.state === 'downloading' ? tx('DOWNLOADING_AND_VERIFYING', u.percent) : u.state === 'ready' ? tx('DOWNLOAD_COMPLETE_READY_TO_INSTALL') : u.size > 0 ? tx('NEEDS_TO_BE_DOWNLOADED_2', mb(u.size)) : ''}</p>
    {(error || msg) && <p className="err" role="alert">{error || msg}</p>}
    <div className="pathrow">
      {(u.state === 'available' || u.state === 'error') && u.size > 0 && <button type="button" className="btn pri" onClick={() => run({ do: 'download' })}>{tx('UPDATE')}</button>}
      {u.state === 'ready' && <button type="button" className="btn pri" onClick={apply}>{tx('INSTALL_AND_RESTART')}</button>}
      <button type="button" className="pick" id="up-close" onClick={close}>{tx('LATER')}</button>
    </div>
    {u.auto && <div className="pathrow" style={{ marginTop: 14 }}>
      <label htmlFor="up-snooze">{tx('DO_NOT_REPEAT_WITHIN')}</label>
      <input id="up-snooze" type="number" min="0.01" max="365" step="any" value={days} onChange={e => setDays(e.target.value)} style={{ width: 90 }} />
      <span>{tx('DAY')}</span>
      <button type="button" className="pick" disabled={!(Number(days) > 0)} onClick={() => call({ body: { do: 'snooze', days: Number(days) } }).then(close).catch(e => setError(e.message))}>{tx('AGREE')}</button>
      <button type="button" className="pick" id="up-off" onClick={() => call({ method: 'PUT', body: { auto: false } }).catch(e => setError(e.message))}>{tx('TURN_OFF_AUTO_CHECK')}</button>
    </div>}
  </div></div>;
}

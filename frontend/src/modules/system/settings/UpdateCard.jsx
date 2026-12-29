/* Version, how often to look for a newer release, and the manual check. Installing happens in UpdateDialog. */
import { tx, fromServer } from '../../../i18n/core.js';
import { useCallback, useEffect, useState } from 'react';
import { api } from '../../../lib/api.js';
import { Card, Check, Text } from '../../../components/ui.jsx';

export const openUpdate = detail => window.dispatchEvent(new CustomEvent('vt-update', { detail }));

export default function UpdateCard({ active }) {
  const [u, setU] = useState(null);
  const [token, setToken] = useState('');
  const [error, setError] = useState('');
  const [days, setDays] = useState(null); // null: not being edited
  const call = useCallback(options => api('/api/update', options).then(x => { setU(x); setError(''); return true; }).catch(e => setError(e.message)), []);
  useEffect(() => { if (active) call(); }, [active, call]);
  useEffect(() => { // the dialog changes these settings too
    const changed = () => call();
    window.addEventListener('vt-update-saved', changed);
    return () => window.removeEventListener('vt-update-saved', changed);
  }, [call]);

  const save = body => call({ method: 'PUT', body });
  const check = () => api('/api/update', { body: { do: 'check' } }).then(x => { setU(x); setError(''); if (x.changed.length || x.modules.some(m => !m.installed)) openUpdate(x); }).catch(e => setError(e.message));
  const found = ['available', 'ready', 'downloading'].includes(u?.state);
  const msg = fromServer(u?.messageCode, u?.messageArgs, u?.message);
  const saveDays = () => { if (Number(days) > 0) save({ days: Number(days) }); setDays(null); };

  return <Card title={tx('UPDATE')} id="update">
    {u && <p style={{ margin: 0 }}>{tx('IN_USE_2', <b>{u.current || tx('RUNNING_FROM_SOURCE')}</b>, u.latest && <>{' '}{tx('LATEST_RELEASED', <b>{u.latest}</b>, new Date(u.released).toLocaleDateString(document.documentElement.lang || 'vi'))}</>)}</p>}
    {u?.state === 'current' && !msg && <p className="ok">{tx('LATEST_VERSION')}</p>}
    {(error || msg) && <p className="hint" role="alert" style={{ color: 'var(--err)' }}>{error || msg}</p>}
    <div className="checks" style={{ margin: '10px 0' }}>
      <button type="button" className="pick" id="up-check" disabled={u?.state === 'checking' || u?.state === 'downloading'} onClick={check}>{tx('CHECK_FOR_UPDATES')}</button>
      {found && <button type="button" className="btn pri" onClick={() => openUpdate(u)}>{tx('VIEW_UPDATE_TABLE')}</button>}
    </div>
    <Check checked={!!u?.auto} onChange={on => save({ auto: on })}>{tx('PERIODICALLY_CHECK_UPDATES_NOTIFY_ONLY_NO')}</Check>
    {u?.auto && <><label className="f" htmlFor="up-days">{tx('CHECK_EVERY_DAYS_DECIMALS_ALLOWED_E')}</label>
      <input id="up-days" type="number" min="0.01" max="365" step="any" value={days ?? u.days} onChange={e => setDays(e.target.value)} onBlur={saveDays} /></>}
    <label className="f" htmlFor="up-token">{tx('READ_ONLY_GITHUB_TOKEN_PRIVATE_REPO', u?.hasToken && ' ' + tx('SAVED_2'))}</label>
    <div className="pathrow"><Text id="up-token" type="password" value={token} onChange={setToken} autoComplete="off" placeholder={u?.hasToken ? tx('ENTER_TO_REPLACE_THE_TOKEN') : 'github_pat_…'} />
      <button type="button" className="pick" disabled={!token.trim()} onClick={() => save({ token }).then(ok => ok && setToken(''))}>{tx('SAVE_TOKEN')}</button></div>
    <p className="hint">{tx('ONLY_CHANGED_PARTS_DOWNLOADED_VERIFIED_SHA')}</p>
  </Card>;
}

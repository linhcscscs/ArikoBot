/* Which Python libraries are missing or old, and whether to use the app's own or the machine's. */
import { tx } from '../../../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useApp } from '../../../state/AppContext.jsx';
import { api } from '../../../lib/api.js';
import { Card, Select } from '../../../components/ui.jsx';
import { useJob, JobStatus } from '../../../components/job.jsx';

const STATUS = { ok: tx('COMPLETE'), missing: tx('MISSING'), old: tx('OLDER_THAN_THE_TESTED_VERSION'), conflict: tx('INCOMPATIBLE') };

export default function LibrariesCard({ active }) {
  const { setup } = useApp();
  const [mode, setMode] = useState(''); // '' = the one in use
  const [data, setData] = useState(null);
  const [error, setError] = useState('');
  const job = useJob();
  const asked = useRef(0); // only the answer for the mode now chosen counts
  const load = useCallback(() => {
    setData(null); setError('');
    const n = ++asked.current;
    api('/api/libraries' + (mode && '?mode=' + mode)).then(d => { if (n === asked.current) setData(d); }).catch(e => { if (n === asked.current) setError(e.message); });
  }, [mode]);
  useEffect(() => { if (active && setup.ready) load(); }, [active, setup.ready, load]);

  const bad = data?.packages.filter(p => p.status !== 'ok') ?? [];
  const change = !!data && data.mode !== data.current;
  const apply = () => job.run(() => api('/api/libraries', { body: { mode: data.mode } })).then(load);

  return <Card title={tx('PYTHON_LIBRARIES')} id="libraries">
    <label className="f" htmlFor="lib-mode">{tx('GET_LIBRARIES_FROM')}</label>
    <Select id="lib-mode" value={mode || data?.current || 'app'} onChange={setMode} options={[['app', tx('APP_DOWNLOADED_INTO_APP_FOLDER')], ['machine', tx('MACHINE_USE_WHAT_ALREADY_HERE_DOWNLOAD')]]} />
    {!data && !error && <p className="hint" role="status">{tx('CHECKING')}</p>}
    {error && <p className="err" role="alert">{error}</p>}
    {data && <p className={bad.length ? 'warn' : 'ok'}>{bad.length ? tx('PACKAGES_TO_DOWNLOAD', bad.length, data.packages.length) : tx('ALL_PACKAGES', data.packages.length)}
      {data.current === 'machine' ? ' ' + tx('USING_THE_SYSTEM_LIBRARY') : ' ' + tx('USING_THE_APPS_LIBRARY')}</p>}
    {bad.length > 0 && <table className="lt"><thead><tr><th>{tx('PACKAGE')}</th><th>{tx('PRESENT')}</th><th>{tx('TESTED_VERSION')}</th><th>{tx('STATUS')}</th></tr></thead>
      <tbody>{bad.map(p => <tr key={p.name} data-package={p.name}><td>{p.name}</td><td>{p.installed || '—'}</td><td>{p.tested || '—'}</td><td className="warn">{STATUS[p.status]}</td></tr>)}</tbody></table>}
    <div className="pathrow" style={{ marginTop: 10 }}>
      <button type="button" className="pick" id="lib-check" disabled={job.busy} onClick={load}>{tx('CHECK_AGAIN')}</button>
      {data && !data.custom && (change || bad.length > 0) && <button type="button" className="btn pri" id="lib-apply" disabled={job.busy} onClick={apply}>
        {change ? (bad.length ? tx('DOWNLOAD_PACKAGES_THEN_SWITCH', bad.length) : tx('MOVE_TO')) : tx('DOWNLOAD_PACKAGES', bad.length)}</button>}
    </div>
    <JobStatus state={job.state}>{() => <div className="res ok">{tx('DONE_NEXT_RUN_WILL_USE_LIBRARY')}</div>}</JobStatus>
    <p className="hint">{tx('CHOOSING_MACHINE_REQUIRES_PYTHON_3_10')}</p>
  </Card>;
}

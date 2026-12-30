/* Watch folder: videos dropped into it are translated with a preset. */
import { tx, fromServer } from '../../i18n/core.js';
import { useCallback, useEffect, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api } from '../../lib/api.js';
import { jobFields, loadLast, loadPresets, migrateStyle, START, settingsOf } from '../../lib/videoJob.js';
import { Card, Select, PathInput, Msg } from '../../components/ui.jsx';

const STATUS = { queued: tx('WAITING'), running: tx('RUNNING'), done: tx('DONE_2'), error: tx('ERROR_2') };

export default function WatchPage({ active }) {
  const app = useApp();
  const [state, setState] = useState({ enabled: false, folder: '', jobs: [] });
  const [folder, setFolder] = useState('');
  const [preset, setPreset] = useState('');
  const [presets, setPresets] = useState({});
  const [msg, setMsg] = useState(null);
  const load = useCallback(() => api('/api/watch').then(d => { setState(d); setMsg(m => m?.load ? null : m); return d; }).catch(e => setMsg({ text: e.message, load: true })), []);

  useEffect(() => {
    if (!active) return;
    setPresets(loadPresets());
    load().then(d => d?.folder && setFolder(f => f || d.folder));
    const timer = setInterval(load, 5000);
    return () => clearInterval(timer);
  }, [active, load]);

  const put = async enabled => {
    setMsg(null);
    const p = presets[preset];
    const v = p ? { ...START, ...settingsOf({ ...START, ...p.v }) } : loadLast();
    try {
      await api('/api/watch', { method: 'PUT', body: { enabled, folder, settings: enabled ? { ...jobFields(v, migrateStyle(p?.style || app.style), app), review: false } : {} } });
      setMsg({ ok: true, text: enabled ? tx('WATCHING_ONLY_FILES_DROPPED_FROM_NOW') : tx('WATCHING_TURNED_OFF') });
      load();
    } catch (e) { setMsg({ text: e.message }); }
  };

  return <>
    <Card title={tx('WATCHED_FOLDER')}>
      <label className="f" htmlFor="wa-folder">{tx('FOLDER')}</label>
      <PathInput id="wa-folder" value={folder} onChange={setFolder} placeholder={tx('EXAMPLE_WATCH_FOLDER')} pick={[['folder', tx('CHOOSE')]]} startFromSelf />
      <label className="f" htmlFor="wa-preset" style={{ marginTop: 12 }}>{tx('SETTINGS_USED_EACH_VIDEO_PRESETS_SAVED')}</label>
      <Select id="wa-preset" value={preset} onChange={setPreset} options={[['', tx('CURRENT_SETTINGS_VIDEO_TAB')], ...Object.keys(presets).map(k => [k, k])]} />
      <div className="wf-bar" style={{ marginTop: 12 }}>
        <button type="button" className="btn pri" id="wa-on" onClick={() => put(true)}>{state.enabled ? tx('UPDATE') : tx('START_WATCHING')}</button>
        {state.enabled && <button type="button" className="btn" id="wa-off" onClick={() => put(false)}>{tx('OFF_2')}</button>}
        <span className={state.enabled ? 'ok' : 'hint'} id="wa-state">{state.enabled ? tx('WATCHING', state.folder) : tx('OFF_3')}</span>
      </div>
      <Msg msg={msg} />
      <p className="hint">{tx('APP_MUST_STAY_OPEN_FILE_PROCESSED', <code>.vi.</code>)}</p>
    </Card>
    <Card title={tx('JOBS_RUN_AUTOMATICALLY')}>
      {state.jobs?.length ? <table className="lt"><tbody><tr><th>{tx('SOURCE')}</th><th>{tx('STATUS')}</th></tr>
        {state.jobs.map(j => { const err = fromServer(j.errorCode, j.errorArgs, j.error), step = fromServer(j.stepCode, j.stepArgs, j.step); return <tr key={j.id}><td translate="no">{j.name}</td><td>{err || (STATUS[j.status] || j.status) + (j.status === 'running' ? ' · ' + step : '')}</td></tr>; })}
      </tbody></table> : <p className="hint">{tx('NONE_YET_RESULTS_ALSO_UNDER_SYSTEM')}</p>}
    </Card>
  </>;
}

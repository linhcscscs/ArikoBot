/* The service for people elsewhere (ArikoBot.Web/Portal.cs): switch it on, and hand out invite codes. */
import { tx } from '../../../i18n/core.js';
import { useEffect, useState } from 'react';
import { api } from '../../../lib/api.js';
import { MODELS } from '../../../lib/langs.js';
import { Card, Check, Field, Msg, Select, Text } from '../../../components/ui.jsx';

export default function PortalCard({ active }) {
  const [data, setData] = useState(null); // null: this server has no such service (plain Python server)
  const [f, setF] = useState(null);
  const [password, setPassword] = useState('');
  const [name, setName] = useState('');
  const [code, setCode] = useState('');
  const [msg, setMsg] = useState(null);
  const [busy, setBusy] = useState(false); // a double click must not make two codes: the first would be shown never
  // the form keeps what was typed and not saved yet, with the stamp of the copy it was filled from; fresh: the app's copy replaces it
  const load = fresh => api('/api/portal').then(d => { setData(d); setF(old => (!fresh && old) || { ...d.settings, seen: d.seen }); }).catch(() => {});
  useEffect(() => { if (active) load(); }, [active]);
  if (!data) return null;
  const set = k => v => setF({ ...f, [k]: v });
  const act = async (work, done) => { setBusy(true); try { await work(); setMsg(done ? { ok: true, text: done } : null); } catch (e) { setMsg({ text: e.message }); } finally { setBusy(false); } };
  const save = () => act(async () => {
    const { seen, ...s } = f;
    // changed in another window since it was read (409 RECORD_CHANGED_ELSEWHERE): the app's message is shown and the form shows the app's copy
    const d = await api('/api/portal', { method: 'PUT', body: { settings: { ...s, port: +s.port || 8443, maxUploadMb: +s.maxUploadMb || 500, jobsPerDay: +s.jobsPerDay || 10, keepHours: +s.keepHours || 24 }, certPassword: password || null, seen } })
      .catch(e => { if (e.status === 409 || e.status === 404) load(true); throw e; });
    setData(d); setF({ ...d.settings, seen: d.seen }); setPassword('');
  }, tx('SAVED_READY_TO_USE'));

  return <Card title={tx('REMOTE_USERS')} id="portal">
    <p className="hint">{tx('SEPARATE_PAGE_OTHER_PEOPLE_THEY_ONLY')}</p>
    <Check id="portal-on" checked={f.enabled} onChange={set('enabled')}>{tx('LET_INVITED_PEOPLE_IN')}</Check>
    <div className="grid">
      <Field label={tx('PORT')}><Text id="portal-port" value={String(f.port)} onChange={set('port')} inputMode="numeric" /></Field>
      <Field label={tx('HTTPS_CERTIFICATE_PFX_OPTIONAL')}><Text value={f.certPath} onChange={set('certPath')} placeholder={tx('EXAMPLE_CERTIFICATE')} /></Field>
      <Field label={tx('CERTIFICATE_PASSWORD')}><Text type="password" value={password} onChange={setPassword} autoComplete="off" placeholder={data.hasPassword ? '••••••' : ''} /></Field>
      <Field label={tx('SIZE_PER_UPLOAD_MB')}><Text value={String(f.maxUploadMb)} onChange={set('maxUploadMb')} inputMode="numeric" /></Field>
      <Field label={tx('JOBS_PER_PERSON_PER_DAY')}><Text value={String(f.jobsPerDay)} onChange={set('jobsPerDay')} inputMode="numeric" /></Field>
      <Field label={tx('KEEP_RESULTS_HOURS')}><Text value={String(f.keepHours)} onChange={set('keepHours')} inputMode="numeric" /></Field>
      <Field label={tx('SPEECH_MODEL')}><Select value={f.model} onChange={set('model')} options={MODELS} /></Field>
    </div>
    <button type="button" className="go" id="portal-save" style={{ marginTop: 12 }} disabled={busy} onClick={save}>{tx('SAVE')}</button>
    {data.state && <p className="ok" id="portal-state">{tx('RUNNING_AT', <code>{data.state}</code>)}</p>}
    {data.error && <p className="err" role="alert">{tx('COULD_NOT_OPEN', data.error)}</p>}
    <p className="hint">{tx('WITHOUT_CERTIFICATE_PAGE_ONLY_OPEN_COMPUTER', <code>{`cloudflared tunnel --url http://127.0.0.1:${f.port}`}</code>)}</p>
    <label className="f" htmlFor="portal-name" style={{ marginTop: 14 }}>{tx('INVITE_CODES_ONE_PER_PERSON')}</label>
    <div className="pathrow">
      <input id="portal-name" type="text" maxLength="40" value={name} onChange={e => setName(e.target.value)} placeholder={tx('NAME_OF_THE_INVITED_PERSON')} aria-label={tx('NAME_OF_THE_INVITED_PERSON')} />
      <button type="button" className="btn" id="portal-invite" disabled={busy} onClick={() => act(async () => { setCode((await api('/api/portal/guests', { body: { name } })).code); setName(''); await load(); })}>{tx('CREATE_CODE')}</button>
    </div>
    {code && <p className="ok" role="status">{tx('NEW_CODE_SHOWN_ONLY_ONCE', <code id="portal-code" translate="no">{code}</code>)}</p>}
    {data.guests.map(g => <div className="voice-item" key={g.id}><div translate="no">{g.name}</div>
      <button type="button" className="pick" aria-label={tx('REVOKE') + ' ' + g.name} onClick={() => confirm(tx('REVOKE_S_CODE_THEIR_JOBS_FILES', g.name)) && act(async () => { await api('/api/portal/guests/' + g.id, { method: 'DELETE' }); setCode(''); await load(); })}>{tx('REVOKE')}</button></div>)}
    <Msg msg={msg} />
  </Card>;
}

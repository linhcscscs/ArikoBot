import { tx } from '../../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../../state/AppContext.jsx';
import { api } from '../../../lib/api.js';
import { flush } from '../../../lib/prefs.js';
import { LANGS, MODELS } from '../../../lib/langs.js';
import { PROVIDERS } from '../../../lib/providers.js';
import { Card, Field, Select, Text, Area, Check, PathInput } from '../../../components/ui.jsx';
import { useJob, JobStatus } from '../../../components/job.jsx';
import { namePreview } from '../../../lib/names.js';
import AccountSwitch, { accountName } from './AccountSwitch.jsx';

/* the coded answer of POST /api/prefs/test; the provider's own words are never shown (they could repeat the key) */
const TESTED = { ok: 'ACC_RESULT_OK', wrong_key: 'ACC_RESULT_WRONG_KEY', no_quota: 'ACC_RESULT_NO_QUOTA', unreachable: 'ACC_RESULT_UNREACHABLE',
  address: 'AI_ADDRESS_MUST_HTTPS_COMPUTER', missing: 'ACC_RESULT_MISSING' };

/* named AI accounts: add, edit, replace the key, delete, use one, try one */
function Accounts() {
  const { s, accounts, pickAccount, addAccount, changeAccount, deleteAccount, accountKey, setAccountKey } = useApp();
  const [tried, setTried] = useState({});
  // the answer of a test is about the key and address it was made with
  const runs = useRef({}); // per account: a test answered after its key or address changed is dropped
  const stale = id => { runs.current[id] = (runs.current[id] || 0) + 1; setTried(t => ({ ...t, [id]: undefined })); };
  const addButton = useRef(null), added = useRef('');
  useEffect(() => { // the card just added is the next thing to fill in
    if (!added.current) return;
    document.getElementById('acct-' + added.current)?.querySelector('input')?.focus();
    added.current = '';
  }, [accounts]);
  const del = a => { if (confirm(tx('ACC_DELETE_CONFIRM', accountName(a)))) { deleteAccount(a.id); addButton.current.focus(); } };
  const test = async id => {
    if (tried[id]?.busy) return;
    setTried(t => ({ ...t, [id]: { busy: true } }));
    const n = runs.current[id] || 0;
    let r;
    try { await flush(); r = await api('/api/prefs/test', { body: { account: id } }); } catch { r = { result: 'unreachable' }; }
    if (n === (runs.current[id] || 0)) setTried(t => ({ ...t, [id]: r }));
  };
  const said = r => r.busy ? tx('ACC_TESTING') : TESTED[r.result] ? tx(TESTED[r.result]) : tx('ACC_RESULT_FAILED', r.status ? ` (HTTP ${r.status})` : '');
  return <>
    {accounts.map(a => {
      const on = a.id === s.racct, edit = k => v => { if (k !== 'name') stale(a.id); changeAccount(a.id, { [k]: v }); }, r = tried[a.id];
      return <fieldset key={a.id} className="acct" id={'acct-' + a.id} style={{ border: '1px solid var(--line)', borderRadius: 8, padding: 12, marginTop: 12 }}>
        <legend translate="no">{accountName(a)}{on && <b> · {tx('IN_USE')}</b>}</legend>
        <div className="grid">
          <Field label={tx('NAME')}><Text value={a.name} onChange={edit('name')} maxLength="60" placeholder={tx('ACC_NAME_PLACEHOLDER')} /></Field>
          <Field label={tx('PROVIDER')}><Select value={a.refine} onChange={v => { if (v === a.refine) return; stale(a.id); changeAccount(a.id, { refine: v, rurl: '', rmodel: '' }); }} options={PROVIDERS} /></Field>
          <Field label={tx('MODEL_EMPTY_DEFAULT')}><Text value={a.rmodel} onChange={edit('rmodel')} /></Field>
          <Field label={tx('BASE_URL_OPTIONAL')}><Text value={a.rurl} onChange={edit('rurl')} placeholder="http://localhost:11434/v1" /></Field>
          <Field label="API key"><Text type="password" value={accountKey(a.id)} onChange={v => { stale(a.id); setAccountKey(a.id, v); }} autoComplete="off" placeholder={tx('STORED_ENCRYPTED_ON_THIS_MACHINE')} /></Field>
        </div>
        <div className="row" style={{ display: 'flex', gap: 8, flexWrap: 'wrap', marginTop: 8 }}>
          {/* aria-disabled, not disabled: the pressed button keeps the focus */}
          <button type="button" className="btn acct-use" aria-disabled={on} style={on ? { opacity: .6, cursor: 'default' } : undefined} onClick={() => !on && pickAccount(a.id)}>{on ? tx('IN_USE') : tx('ACC_USE')}</button>
          <button type="button" className="btn acct-test" aria-disabled={!!r?.busy} onClick={() => test(a.id)}>{tx('ACC_TEST')}</button>
          <button type="button" className="btn acct-del" onClick={() => del(a)}>{tx('DELETE')}</button>
        </div>
        {r && <div className={'res ' + (r.result === 'ok' ? 'ok' : r.busy ? '' : 'err')} role="status">{said(r)}</div>}
      </fieldset>;
    })}
    <button type="button" className="btn" id="acct-add" ref={addButton} style={{ marginTop: 12 }} onClick={() => { added.current = addAccount({ refine: 'openai' }); }}>{tx('ACC_ADD')}</button>
    <p className="hint">{tx('ACC_HINT')}</p>
  </>;
}

export default function TranslationPage() {
  const { s, set, setup, config } = useApp();
  const [pf, setPf] = useState({ src: 'en', tgt: 'vi', model: 'small' });
  const job = useJob();
  const to = k => v => set(k, v);

  return <>
    <Card title={tx('TRANSLATED_TEXT')}>
      <div className="checks"><Check checked={s.accents} onChange={to('accents')}>{tx('WITH_DIACRITICS')}</Check></div>
      <p className="hint">{tx('UNTICK_WRITE_SUBTITLES_VIDEO_TEXT_IMAGE')}</p>
    </Card>
    <Card title={tx('IMPROVE_WORDING_WITH_EXTERNAL_AI')}>
      <Field label={tx('ACC_SWITCH')}><AccountSwitch id="s-account" /></Field>
      <div className="grid" style={{ marginTop: 14 }}>
        <Field label={tx('PROVIDER')}><Select id="s-refine" value={s.refine} onChange={v => { if (v !== s.refine) { set('rmodel', ''); set('rurl', ''); } set('refine', v); }} options={[['', tx('DO_NOT_USE')], ...PROVIDERS]} /></Field>
        {s.refine && <>
          {/* an account in use is edited on its own card below */}
          {!s.racct && <Field label={tx('MODEL_EMPTY_DEFAULT')}><Text value={s.rmodel} onChange={to('rmodel')} /></Field>}
          {!s.racct && <Field label={tx('BASE_URL_OPTIONAL')}><Text value={s.rurl} onChange={to('rurl')} placeholder="http://localhost:11434/v1" /></Field>}
          <Field label="API key"><Text id="s-key" type="password" value={s.rkey} onChange={to('rkey')} autoComplete="off" placeholder={tx('STORED_ENCRYPTED_ON_THIS_MACHINE')} /></Field>
        </>}
      </div>
      <Accounts />
      <p className="hint">{tx('AFTER_RAW_TRANSLATION_ONLY_NO_IMAGES', <b>{tx('TEXT')}</b>)}</p>
    </Card>
    <Card title={tx('GLOSSARY')}>
      <Area rows="4" maxLength="5000" value={s.gloss} onChange={to('gloss')} aria-label={tx('GLOSSARY')} placeholder={tx('ONE_PER_LINE_TEXT_TRANSLATION_TEXT')} />
      <p className="hint">{tx('REPLACE_EXACT_PHRASES_CASE_INSENSITIVE_VIDEO')}</p>
    </Card>
    <Card title={tx('PRE_DOWNLOAD_MODELS_OFFLINE_USE')}>
      <div className="grid">
        <Field label={tx('SOURCE_LANGUAGE')}><Select value={pf.src} onChange={v => setPf({ ...pf, src: v })} options={LANGS} /></Field>
        <Field label={tx('TRANSLATE_TO')}><Select value={pf.tgt} onChange={v => setPf({ ...pf, tgt: v })} options={LANGS} /></Field>
        <Field label={tx('SPEECH_MODEL')}><Select value={pf.model} onChange={v => setPf({ ...pf, model: v })} options={MODELS} /></Field>
      </div>
      <button type="button" className="go" style={{ marginTop: 12 }} disabled={!setup.ready || job.busy} onClick={() => job.run(() => api('/api/prefetch', { body: pf }))}>{tx('SAVE_TO_THIS_COMPUTER')}</button>
      <JobStatus state={job.state}>{() => <div className="res ok">{tx('DOWNLOAD_COMPLETE')}</div>}</JobStatus>
      <p className="hint">{tx('DOWNLOAD_ONCE_WHILE_ONLINE_AFTER_LANGUAGE')}</p>
    </Card>
    <Card title={tx('FILE_EXPORT_PATTERN')}>
      <label className="f" htmlFor="s-export">{tx('SUBFOLDER_CUSTOM_PATH_JOBS_RUN_FROM')}</label>
      <PathInput id="s-export" value={s.exp} onChange={to('exp')} placeholder={tx('E_G_MOVIE_1_D_TRANSLATE')} pick={[['folder', tx('CHOOSE')]]} />
      <p className="hint">{tx('NAME_SUBFOLDER_CREATED', <code>{config.exportRoot || '…'}</code>)}</p>
      <label className="f" htmlFor="s-pattern" style={{ marginTop: 14 }}>{tx('OUTPUT_FILE_NAMING_PATTERN_DEFAULT_EVERY')}</label>
      <Text id="s-pattern" value={s.name} onChange={to('name')} placeholder="{name}.{lang}" />
      <p className="hint">{tx('USE_ORIGINAL_FILE_NAME_TARGET_LANGUAGE', <code>{'{name}'}</code>, <code>{'{lang}'}</code>, <code>{'{type}'}</code>, <code>{'{date}'}</code>, <code>{'{time}'}</code>, <code>{'{job}'}</code>, <b translate="no">{namePreview(s.name)}</b>)}</p>
    </Card>
  </>;
}

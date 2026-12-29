/* Move to another machine: one file with the ticked parts, plus voices and models if wanted. */
import { tx, fromServer } from '../../../i18n/core.js';
import { useEffect, useState } from 'react';
import { api } from '../../../lib/api.js';
import { Card, Check, Msg, PathInput } from '../../../components/ui.jsx';

const PARTS = [['settings', tx('INTERFACE_SETTINGS_FEATURE_TOGGLES_PRESETS')], ['workflow', tx('WORKFLOW')], ['skills', tx('SKILLS')],
  ['agents', tx('AGENTS_AND_AGENT_SKILLS')], ['agentData', tx('AGENT_MEMORY_AND_HISTORY')], ['limits', tx('AGENT_RESOURCE_AND_COST_LIMITS')],
  ['affiliate', tx('AFFILIATE_LINK_TEMPLATE')], ['products', tx('PRODUCTS_BOOK')], ['stats', tx('POST_STATS')], ['ledger', tx('LEDGER_TITLE')], ['bio', tx('BIO_TITLE')], ['channels', tx('CHANNEL_WATCH')], ['bots', tx('TELEGRAM_DISCORD_BOTS_ID_LISTS')], ['secrets', tx('API_KEYS_BOT_TOKENS_SOCIAL_ACCOUNTS')]];

const GROUPS = [['voices', tx('READING_VOICE')], ['profiles', tx('TRAINED_VOICES_INCLUDING_VOICE_RECORDINGS')], ['models', 'Model']];
const mb = n => n >= 1e9 ? (n / 1e9).toFixed(1) + ' GB' : Math.max(0.1, n / 1e6).toFixed(1) + ' MB';

/* voices and models, one tick each, with a whole group at once */
function Files({ items, ticked, set, prefix }) {
  return GROUPS.map(([group, label]) => {
    const mine = items.filter(i => i.group === group), ids = mine.map(i => i.id);
    if (!mine.length) return null;
    return <details key={group} id={prefix + group}><summary>{tx('ITEMS', label, ids.filter(i => ticked.includes(i)).length, mine.length, mb(mine.reduce((t, i) => t + i.size, 0)))}</summary>
      <div className="checks">
        <Check id={prefix + group + '-all'} checked={ids.every(i => ticked.includes(i))} onChange={on => set([...ticked.filter(x => !ids.includes(x)), ...(on ? ids : [])])}><b>{tx('ALL')}</b></Check>
        {mine.map(i => <Check key={i.id} checked={ticked.includes(i.id)} onChange={on => set(on ? [...ticked, i.id] : ticked.filter(x => x !== i.id))}>{fromServer(i.nameCode, null, i.name)} ({mb(i.size)}){i.programs > 0 && <> <b>{tx('PROGRAM_LIKE_FILES', i.programs)}</b></>}</Check>)}
      </div></details>;
  });
}

function Parts({ ticked, set, only, prefix, label }) {
  return <div className="checks" role="group" aria-label={label}>{PARTS.filter(([k]) => !only || only[k]).map(([k, label]) =>
    <Check key={k} id={prefix + k} checked={ticked.includes(k)} onChange={on => set(on ? [...ticked, k] : ticked.filter(x => x !== k))}>{label}</Check>)}</div>;
}

export default function BackupCard({ active }) {
  const [out, setOut] = useState(PARTS.map(p => p[0]).filter(k => k !== 'secrets'));
  const [outPass, setOutPass] = useState('');
  const [local, setLocal] = useState([]); // voices and models on this machine
  const [outFiles, setOutFiles] = useState([]);
  const [path, setPath] = useState('');
  const [file, setFile] = useState(null); // {sections, items} of the file at path
  const [take, setTake] = useState([]);
  const [takeFiles, setTakeFiles] = useState([]);
  const [pass, setPass] = useState('');
  const [rights, setRights] = useState(false);
  const [busy, setBusy] = useState('');
  const [msg, setMsg] = useState(null);
  const fail = e => setMsg({ text: e.message });
  // the plain Python server has no backup: the list just stays empty there
  useEffect(() => { if (active) api('/api/backup/files').then(setLocal).catch(e => { if (e.status !== 404) fail(e); }); }, [active]);

  const work = (what, promise) => { setBusy(what); setMsg(null); promise.catch(fail).finally(() => setBusy('')); };
  const exportFile = () => work(tx('EXPORTING_MODELS_MAY_TAKE_FEW_MINUTES'), api('/api/backup/export', { body: { sections: out, password: outPass, items: outFiles } })
    .then(x => { setOutPass(''); setMsg({ ok: true, text: tx('EXPORTED', mb(x.size), x.path) }); }));
  const open = () => { setFile(null); work(tx('CHECKING_FILE'), api('/api/backup/inspect', { body: { path: path.trim() } }).then(x => {
    setFile(x); setTake(x.sections.filter(k => k !== 'secrets')); setTakeFiles(x.items.map(i => i.id)); setRights(false); setPass('');
  })); };
  const importFile = () => {
    if (!confirm(tx('ONLY_IMPORT_FILES_MADE_BY_SOMEONE'))) return;
    // model weights that run code when loaded (.pt/.pth/.th/.bin): the server refuses them until the user says yes to its own warning
    const send = programs => api('/api/backup/import', { body: { path: path.trim(), sections: take, password: pass, restoreRights: rights, items: takeFiles, programs } });
    work(tx('IMPORTING'), send(false).catch(e => { if (e.code !== 'BACKUP_HAS_PROGRAM_FILES' || !confirm(e.message + '\n\n' + tx('IMPORT_PROGRAM_FILES_ANYWAY'))) throw e; return send(true); })
      // reload at once: what is on screen is older than what was just imported
      .then(r => {
        const format = n => Array.isArray(n) ? n.map(p => fromServer(p.code, p.args, p.text)).join('') : fromServer(n.code, n.args, n.text);
        const notes = r.noteCodes ? r.noteCodes.map(format) : (r.notes || []);
        alert([tx('IMPORTED'), ...notes].join('\n'));
        location.reload();
      }));
  };

  return <Card title={tx('BACKUP_AND_MIGRATION')} id="backup">
    <b style={{ display: 'block', marginBottom: 5 }}>{tx('CHOOSE_ITEMS_TO_EXPORT')}</b>
    <Parts ticked={out} set={setOut} prefix="bk-out-" label={tx('CHOOSE_ITEMS_TO_EXPORT')} />
    {out.includes('secrets') && <><label className="f" htmlFor="bk-pass">{tx('PASSWORD_FILE_8_CHARACTERS_IF_FORGOTTEN')}</label>
      <input id="bk-pass" type="password" autoComplete="new-password" value={outPass} onChange={e => setOutPass(e.target.value)} /></>}
    <Files items={local} ticked={outFiles} set={setOutFiles} prefix="bk-out-" />
    <button type="button" className="pick" id="bk-export" style={{ marginTop: 10 }} disabled={!!busy || !(out.length || outFiles.length)} onClick={exportFile}>{tx('EXPORT_FILE')}</button>

    <label className="f" htmlFor="bk-path" style={{ marginTop: 14 }}>{tx('IMPORT_FROM_ZIP_JSON_FILE')}</label>
    <PathInput id="bk-path" value={path} onChange={v => { setPath(v); setFile(null); }} placeholder="D:\videotranslator-backup-….zip" pick={[['file', tx('CHOOSE')]]} />
    <button type="button" className="pick" id="bk-open" style={{ marginTop: 8 }} disabled={!!busy || !path.trim()} onClick={open}>{tx('READ_FILE')}</button>
    {file && <>
      <Parts ticked={take} set={setTake} only={Object.fromEntries(file.sections.map(k => [k, true]))} prefix="bk-in-" label={tx('IMPORT')} />
      <Files items={file.items} ticked={takeFiles} set={setTakeFiles} prefix="bk-in-" />
      {take.includes('agents') && <Check id="bk-rights" checked={rights} onChange={setRights}>{tx('ALSO_RESTORE_AGENT_PERMISSIONS_LIMITS_ONLY')}</Check>}
      {take.includes('secrets') && <><label className="f" htmlFor="bk-in-pass">{tx('FILE_PASSWORD')}</label>
        <input id="bk-in-pass" type="password" autoComplete="off" value={pass} onChange={e => setPass(e.target.value)} /></>}
      <button type="button" className="btn pri" id="bk-import" style={{ marginTop: 10 }} disabled={!!busy || !(take.length || takeFiles.length)} onClick={importFile}>{tx('IMPORT')}</button>
    </>}
    {busy && <p className="hint" role="status">{busy}</p>}
    <Msg msg={msg} />
    <p className="hint">{tx('EXPORT_GOES_OUTPUT_FOLDER_DATA_ONLY')}</p>
  </Card>;
}

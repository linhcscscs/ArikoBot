/* Export and import folders: the ones asked for by the installer, changeable at any time. */
import { tx } from '../../../i18n/core.js';
import { useEffect, useState } from 'react';
import { useApp } from '../../../state/AppContext.jsx';
import { api } from '../../../lib/api.js';
import { Card, Check, PathInput, Msg } from '../../../components/ui.jsx';

export default function FoldersCard() {
  const { config, setConfig } = useApp();
  const [form, setForm] = useState({ exportRoot: '', importRoot: '', autoExport: false });
  const [msg, setMsg] = useState(null);
  useEffect(() => { if (config.exportRoot) setForm({ exportRoot: config.exportRoot, importRoot: config.importRoot, autoExport: config.autoExport }); }, [config]);
  const set = k => v => setForm(f => ({ ...f, [k]: v }));
  const save = async body => {
    try { setConfig(await api('/api/config', { method: 'PUT', body })); setMsg({ ok: true, text: tx('SAVED_READY_TO_USE') }); }
    catch (e) { setMsg({ text: e.message }); }
  };

  return <Card title={tx('FOLDER')} id="folders">
    <label className="f" htmlFor="cfg-export">{tx('OUTPUT_FOLDER')}</label>
    <PathInput id="cfg-export" value={form.exportRoot} onChange={set('exportRoot')} pick={[['folder', tx('CHOOSE')]]} startFromSelf />
    <div className="checks" style={{ marginTop: 8 }}><Check id="cfg-auto" checked={form.autoExport} onChange={set('autoExport')}>{tx('AUTOMATICALLY_COPY_EVERY_RESULT_FOLDER')}</Check></div>
    <label className="f" htmlFor="cfg-import" style={{ marginTop: 14 }}>{tx('IMPORT_FOLDER_OPENED_WHEN_CLICK_CHOOSE')}</label>
    <PathInput id="cfg-import" value={form.importRoot} onChange={set('importRoot')} placeholder="C:\Videos" pick={[['folder', tx('CHOOSE')]]} startFromSelf />
    <div className="wf-bar" style={{ marginTop: 12, marginBottom: 0 }}>
      <button type="button" className="btn pri" id="cfg-save" onClick={() => save(form)}>{tx('SAVE_FOLDER')}</button>
      <button type="button" className="btn" onClick={() => save({ exportRoot: '', importRoot: '', autoExport: false })}>{tx('RESET_TO_DEFAULT')}</button>
    </div>
    <Msg msg={msg} />
    <p className="hint">{tx('APPLIES_EVERY_BROWSER_OPENING_APP_MACHINE', <code>{config.dataDir || '…'}</code>)}</p>
  </Card>;
}

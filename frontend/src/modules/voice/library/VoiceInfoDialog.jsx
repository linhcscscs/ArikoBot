/* Enter or edit a voice model's information; opens by itself for files copied in by hand. */
import { tx } from '../../../i18n/core.js';
import { useState } from 'react';
import { api } from '../../../lib/api.js';
import { useDialog } from '../../../lib/dialog.js';
import { Text } from '../../../components/ui.jsx';

export const saveVoice = (name, body) => api('/api/library/installed/' + encodeURIComponent(name), { method: 'PUT', body });

export default function VoiceInfoDialog({ voice, isNew, onSave, onClose }) {
  const [v, setV] = useState({ rename: voice.name, label: voice.label || '', note: voice.note || '' });
  const set = k => value => setV(o => ({ ...o, [k]: value }));
  const [busy, setBusy] = useState(false); // a second Save would look for the name the first one has just changed
  const box = useDialog(true, onClose);
  const submit = e => {
    e.preventDefault();
    if (busy) return;
    setBusy(true);
    onSave(v).catch(er => { setBusy(false); alert(er.message); });
  };
  return <div className="dlg" ref={box} role="dialog" aria-modal="true" aria-labelledby="vi-title"><form className="card" onSubmit={submit}>
    <h3 id="vi-title">{isNew ? tx('NEW_MODELS_DETECTED') : tx('EDIT_MODEL_INFO')}</h3>
    {isNew && <p className="hint">{tx('FOUND_COPIED_INTO_VOICE_FOLDER_ENTER', <code>{voice.name}.onnx</code>)}</p>}
    {!voice.hasConfig && <p className="warn">{tx('MISSING_FILE_NEXT_MODEL_PIPER_NEEDS', <code>.onnx.json</code>)}</p>}
    <label className="f" htmlFor="vi-name">{tx('NAME_USED_PIPER_VOICE_FIELD')}</label><Text id="vi-name" value={v.rename} onChange={set('rename')} pattern="[A-Za-z0-9][\w.\-]{0,80}" required />
    <label className="f" htmlFor="vi-label">{tx('DISPLAY_LABEL')}</label><Text id="vi-label" value={v.label} onChange={set('label')} placeholder={tx('E_G_SOUTHERN_FEMALE_VOICE')} />
    <label className="f" htmlFor="vi-note">{tx('NOTES_LANGUAGE_SOURCE_LICENSE')}</label><Text id="vi-note" value={v.note} onChange={set('note')} />
    <div className="pathrow" style={{ marginTop: 14 }}><button className="go" style={{ margin: 0 }} disabled={busy}>{tx('SAVE')}</button>
      <button type="button" className="pick" onClick={onClose}>{isNew ? tx('LATER') : tx('CANCEL')}</button></div>
  </form></div>;
}

/* Named sets of settings. The last used settings are remembered anyway. */
import { tx } from '../../../i18n/core.js';
import { useRef, useState } from 'react';
import { useApp } from '../../../state/AppContext.jsx';
import { storeEdit } from '../../../lib/prefs.js';
import { Select, Text } from '../../../components/ui.jsx';
import { START, settingsOf, loadPresets, migrateStyle } from '../../../lib/videoJob.js';

export default function PresetBar({ v, setV }) {
  const { style, setStyle } = useApp();
  const [presets, setPresets] = useState(loadPresets);
  const [name, setName] = useState('');
  /* edit: the sets saved now -> new sets; applied to the copy the app has, so a set saved in another window stays */
  const edits = useRef(0);
  const store = edit => {
    setPresets(edit); edits.current++;
    storeEdit('vt-presets', text => { let p; try { p = JSON.parse(text); } catch { /* none yet */ } return JSON.stringify(edit(p && typeof p === 'object' ? p : {})); })
      .finally(() => { if (!--edits.current) setPresets(loadPresets()); }).catch(() => {});
  };
  const apply = key => {
    setName(key);
    const p = presets[key];
    if (!p) return;
    setV(old => ({ ...old, ...settingsOf({ ...START, ...p.v }) }));
    setStyle(migrateStyle(p.style)); // a preset saved by 2.0.1 (six fields + pos) lands on the full shape, never on undefined fields
  };
  return <div className="wf-bar" id="presets">
    <Select id="preset-pick" aria-label={tx('PRESET')} style={{ width: 200 }} value={presets[name] ? name : ''} onChange={apply}
      options={[['', tx('PRESET_NONE')], ...Object.keys(presets).map(k => [k, k])]} />
    <Text id="preset-name" aria-label={tx('PRESET_NAME')} style={{ width: 200 }} value={name} onChange={setName} maxLength="40" placeholder={tx('PRESET_NAME')} />
    <button type="button" className="btn" id="preset-save" disabled={!name.trim()} onClick={() => { const set = { v: settingsOf(v), style }, key = name.trim(); store(p => ({ ...p, [key]: set })); }}>{tx('SAVE')}</button>
    <button type="button" className="btn" disabled={!presets[name]} onClick={() => { const gone = name; store(({ [gone]: _, ...rest }) => rest); setName(''); }}>{tx('DELETE')}</button>
    <button type="button" className="btn" onClick={() => { setV(old => ({ ...old, ...settingsOf(START) })); setName(''); }}>{tx('DEFAULT_2')}</button>
  </div>;
}

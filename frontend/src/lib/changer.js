/* The voice changer: what the engine can do (asked once) and how a chosen voice is written into a job or a workflow. */
import { tx } from '../i18n/core.js';
import { useEffect, useState } from 'react';
import { api } from './api.js';
import { storeEdit } from './prefs.js';

let asked;
export const engineInfo = again => {
  if (again) asked = undefined;
  // "not installed" is not kept: the module can be added in Settings while the app runs
  return asked ||= api('/api/changer/info').then(r => { if (r?.missing) asked = undefined; return r; }, e => { asked = undefined; return { missing: true, message: e.message }; });
};
export function useEngine(active = true) {
  const [info, setInfo] = useState(null);
  useEffect(() => { if (active) engineInfo().then(setInfo); }, [active]);
  return [info, () => engineInfo(true).then(setInfo)];
}

/* "" = leave the voice alone; else the JSON the engine takes */
export const voiceValue = (params, ai = '') => JSON.stringify(ai ? { ai, params: {} } : { params });
export const voiceOptions = info => [
  ...(info?.presets || []).slice(1).map(p => [voiceValue(p.params), p.name]),
  ...(info?.voices || []).map(name => [voiceValue(null, name), (tx('AI_VOICE') + ' ') + name]),
];

/* a stored choice the engine no longer offers, in words: the AI voice's name, or "custom" for an effect that is no preset now */
export const voiceLabel = value => { try { const ai = JSON.parse(value).ai; return ai ? tx('AI_VOICE') + ' ' + ai : tx('CUSTOM_EFFECT'); } catch { return value; } };

export const NEUTRAL = { semitones: 0, formant: 1, intonation: 1, autotune: 0, key: 0, scale: 'major', reverb: 0, gain: 1 };
const EMPTY = { input: '', output: '', params: NEUTRAL, preset: '', ai: '', sounds: [], presetKeys: {}, toggleKey: '' };
export const loadChanger = () => { try { return { ...EMPTY, ...JSON.parse(localStorage.getItem('vt-changer')) }; } catch { return { ...EMPTY }; } };

/* the shortcuts as the engine takes them; saved too, so the app can register them when it starts */
export const hotkeyList = (v, presets) => [
  ...(v.toggleKey ? [{ key: v.toggleKey, action: 'toggle' }] : []),
  ...presets.filter(p => v.presetKeys[p.name]).map(p => ({ key: v.presetKeys[p.name], action: 'preset', params: p.params })),
  ...v.sounds.filter(s => s.key && s.path).map(s => ({ key: s.key, action: 'sound', path: s.path, output: v.output, change: s.change, volume: s.volume })),
];
/* edit: the choices the app has saved now -> new choices (the voice page and the sound page, here or in another window, each
   change their own part); resolves once saved, when loadChanger() reads the result */
export const saveChanger = (edit, presets) => storeEdit('vt-changer', text => {
  let v; try { v = JSON.parse(text); } catch { /* none yet */ }
  v = edit({ ...EMPTY, ...(v && typeof v === 'object' ? v : {}) });
  return JSON.stringify({ ...v, hotkeys: hotkeyList(v, presets) });
});

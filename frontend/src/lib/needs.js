/* needs('xtts', apply): runs apply() at once when the module is installed, otherwise after the user has downloaded it. */
import { useEffect, useState } from 'react';
import { api } from './api.js';

const EVENT = 'vt-need';

export async function needs(id, then) {
  let module;
  try { module = (await api('/api/modules')).find(m => m.id === id); } catch { /* the plain Python server cannot tell */ }
  if (!module || module.installed) then();
  else window.dispatchEvent(new CustomEvent(EVENT, { detail: { module, then } }));
}

export const onNeed = handler => {
  const listen = e => handler(e.detail);
  window.addEventListener(EVENT, listen);
  return () => window.removeEventListener(EVENT, listen);
};

/* a voice or engine value that runs on a cloning engine needs its part first (vieneu-rust before vieneu: both start with the same word) */
export const needsFor = (value, then) => { const id = ['xtts', 'vieneu-rust', 'vieneu'].find(e => String(value).startsWith(e)); return id ? needs(id, then) : then(); };

/* the cloning engine used when none was picked: VieNeu reads Vietnamese once it is installed, otherwise XTTS (same rule as tts.default_clone_engine) */
export const defaultCloneEngine = (tgt, modules) => tgt === 'vi' && modules?.find(m => m.id === 'vieneu')?.installed ? 'vieneu' : 'xtts';
/* whether reading text in pictures of this source language needs the EasyOCR part: the same rule as JobRunner.NeedsEasyOcr / ocr.py route();
   an unknown or auto-detected source is not asked for up front */
export const needsEasyOcr = (src, engine = 'auto') => engine === 'easyocr' || engine !== 'rapidocr' && engine !== 'ai' && ['vi', 'hi', 'th', 'ar'].includes(src);
export const isCloneEngine = tts => tts === 'xtts' || tts === 'vieneu' || tts === 'vieneu-rust';

/* A leaf's `needs` in modules/<parent>/index.js: 'lama' blocks the page until it is downloaded, 'lama?' is used by one option
   inside the page only. Given GET /api/modules (null when the server cannot tell), what is missing. */
export const missing = (list, modules) => !modules ? [] : (list || [])
  .map(s => ({ id: s.replace(/\?$/, ''), optional: s.endsWith('?') }))
  .map(n => ({ ...n, module: modules.find(m => m.id === n.id) }))
  .filter(n => n.module && !n.module.installed);

/* one probe for every gate and note (the server runs Python to answer); changed() asks again after a download */
let known = null, later = 0;
export const load = () => known ||= api('/api/modules').catch(e => {
  known = null;
  // 503: the server is still installing its Python; ask again until it can answer, or the gates would stay off all session
  if (e.status === 503 && !later) later = setTimeout(() => { later = 0; changed(); }, 5000);
  return null;
});
export const changed = () => { known = null; window.dispatchEvent(new Event('vt-modules')); };
/* undefined while asking, null when the server cannot tell */
export function useModules() {
  const [list, setList] = useState();
  useEffect(() => {
    let on = true;
    const get = () => load().then(x => on && setList(x));
    get();
    window.addEventListener('vt-modules', get);
    return () => { on = false; window.removeEventListener('vt-modules', get); };
  }, []);
  return list;
}

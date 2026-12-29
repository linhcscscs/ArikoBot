import { store } from './prefs.js';

/* Features can be switched off, alone or a whole module at a time (modules/index.js). Video and the settings tab always stay. */
/* The overlay over the screen needs the desktop window: in a browser the feature is left out altogether. */
export const available = id => id !== 'screen' || !!globalThis.window?.vtOverlay;
const FIXED = ['video', 'settings', 'home']; // never hidden, whatever is stored
export const isFixed = f => !!f.fixed || FIXED.includes(f.id);
export const loadHidden = () => { try { const v = JSON.parse(localStorage.getItem('vt-hidden')); return Array.isArray(v) ? v.filter(id => !FIXED.includes(id)) : []; } catch { return []; } };
/* A parent is a node { features: [...], children: [...] }; its leaves are the features of itself and of every child, deep. */
export const leaves = n => [...(n.features || []), ...(n.children || []).flatMap(leaves)];
/* 'on' / 'off' / 'mixed' from the switchable leaves; a parent with none is 'on' */
export const state = (n, hidden) => {
  const ids = leaves(n).filter(f => !isFixed(f)).map(f => f.id), off = ids.filter(id => hidden.includes(id)).length;
  return off === 0 ? 'on' : off === ids.length ? 'off' : 'mixed';
};
/* the new hidden list after switching a parent on or off: only its non-fixed leaves change */
export const turnParent = (n, on, hidden) => {
  const ids = leaves(n).filter(f => !isFixed(f)).map(f => f.id);
  return on ? hidden.filter(x => !ids.includes(x)) : [...new Set([...hidden, ...ids])];
};
export const saveHidden = ids => store('vt-hidden', JSON.stringify(ids));

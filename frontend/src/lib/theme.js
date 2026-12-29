/* The look of the interface. The colours are CSS variables per [data-theme] (styles.css); "auto" follows Windows. */
import { store } from './prefs.js';

// id, name (a text code: translated where it is drawn), swatches: background, accent, highlight
export const THEMES = [
  ['auto', 'DEFAULT_FOLLOWS_WINDOWS', ['#eef1f6', '#0f1428', '#ffd23f']],
  ['light', 'LIGHT', ['#eef1f6', '#2456c9', '#ffd23f']],
  ['dark', 'DARK', ['#0f1428', '#6fbbed', '#ffd23f']],
  ['simple', 'SIMPLE', ['#f6f7f9', '#1d5bbf', '#1c2029']],
  ['cyber', 'CYBERPUNK', ['#0b0f1e', '#2de2e6', '#ff2e88']],
  ['cinema', 'SCREENING_ROOM', ['#17120f', '#e9a23b', '#ffd23f']],
  ['contrast', 'HIGH_CONTRAST', ['#000000', '#ffffff', '#ffeb3b']],
];
const system = matchMedia('(prefers-color-scheme: dark)');

export const theme = () => { const t = localStorage.getItem('vt-theme'); return THEMES.some(x => x[0] === t) ? t : 'auto'; };
export function applyTheme() {
  const t = theme();
  document.documentElement.dataset.theme = t === 'auto' ? (system.matches ? 'dark' : 'light') : t;
  window.dispatchEvent(new Event('vt-theme')); // the top bar and the settings card show what is in use
}
export function chooseTheme(id) {
  store('vt-theme', id);
  applyTheme();
}
system.addEventListener('change', applyTheme);

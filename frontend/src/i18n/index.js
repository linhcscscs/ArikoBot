/* Which language, and loading it before the first render. */
import { setDictionary, translate, LANGUAGES } from './core.js';
import { store, flush } from '../lib/prefs.js';

export { LANGUAGES, translate } from './core.js';
// one file per module and a common one; vite loads a language's parts only when it is chosen
const FILES = import.meta.glob(['../lang/*.json', '../modules/*/lang/*.json'], { import: 'default' });

export const language = () => localStorage.getItem('vt-lang');

async function read(code) {
  const parts = await Promise.all(Object.entries(FILES).filter(([file]) => file.endsWith(`/${code}.json`)).map(([, load]) => load()));
  return Object.assign({}, ...parts);
}

export async function applyLanguage(code) {
  const chosen = LANGUAGES.some(l => l[0] === code) ? code : 'vi';
  if (chosen === 'vi') setDictionary(await read('vi'), null);
  else setDictionary(await read(chosen), await read('vi'), (await import('./said.json')).default);
  document.documentElement.lang = chosen;
}

export async function chooseLanguage(code) {
  store('vt-lang', code);
  await applyLanguage(code);
  await flush(); // the page reloads next: the app must have the choice first
}

// the browser's own boxes do not go through JSX
for (const name of ['confirm', 'alert']) {
  const native = window[name].bind(window);
  window[name] = message => native(translate(message));
}

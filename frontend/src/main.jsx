import { createRoot } from 'react-dom/client';
import './styles.css';
import { api } from './lib/api.js';
import { loadPrefs, store } from './lib/prefs.js';
import { applyTheme } from './lib/theme.js';
import Mascot from './components/Mascot.jsx';
// App and everything under it is loaded only once the dictionary is: their texts are read as the files load
import { LANGUAGES, language, applyLanguage, chooseLanguage } from './i18n/index.js';

// once per visit; the desktop window has already played it while the server came up
if (window.vtOverlay || sessionStorage.getItem('vt-splash')) document.getElementById('splash')?.remove();
sessionStorage.setItem('vt-splash', '1');

applyTheme(); // at once from what this browser remembers, again when the saved choices arrive

const root = createRoot(document.getElementById('root'));
const show = () => import('./App.jsx').then(({ default: App }) => root.render(<App />));
const open = code => chooseLanguage(code).then(show);

/* the installer's choice (again after every reinstall), else what was chosen here, else ask before anything is shown */
async function start() {
  await loadPrefs();
  applyTheme();
  const installed = (await api('/api/config').catch(() => null))?.language;
  let code = language();
  if (installed && installed !== localStorage.getItem('vt-lang-installed')) {
    store('vt-lang-installed', installed);
    code = installed;
  }
  if (LANGUAGES.some(l => l[0] === code)) return open(code);
  root.render(<div className="langpick" role="dialog" aria-label="Language">
    <Mascot className="mid" motion="wave" hover="wave" size={96} />
    <h1>Ariko Bot</h1>
    <p>Chọn ngôn ngữ · Choose your language · 请选择语言</p>
    {LANGUAGES.map(([c, name]) => <button type="button" className="btn pri" id={'lang-' + c} key={c} onClick={() => open(c)}>{name}</button>)}
  </div>);
}

start().catch(() => applyLanguage('vi').then(show));

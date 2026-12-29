// node tools/i18n_keys.mjs [--missing | --sort | --said] —the interface's texts. Every sentence has a code (START_CHANGING_VOICE);
// {vi,en,zh}.json give the words, in frontend/src/modules/<module>/lang/ for what only that module shows and in
// frontend/src/lang/ for the rest. Pages call tx('CODE', values…). The C# server sends a language code beside each
// Vietnamese sentence (I18n.cs), and the React UI prefers the code; the sentence is kept for old clients, Python and
// the voice engine, each matching vi.json.
// --said rewrites frontend/src/i18n/said.json (the codes of what the server, Python and the engines say) after their sentences change.
// --sort moves every code to the file it belongs in and drops unused ones (add new ones to any file, then run it).
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const src = path.join(root, 'frontend/src');
export const LANGS = ['vi', 'en']; // 'zh' hidden as an interface language in 2.0.1 (owner's order): zh.json stays shipped, new keys need no Chinese
const SORT_LANGS = ['vi', 'en', 'zh']; // --sort keeps zh.json aligned beside vi/en so hidden zh files never drift
export const VIETNAMESE = /[àáảãạăằắẳẵặâầấẩẫậèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđ]/i;
const MODULES = fs.readdirSync(path.join(src, 'modules'), { withFileTypes: true }).filter(e => e.isDirectory()).map(e => e.name);
export const dictionaryFile = (where, lang) => path.join(src, where === 'common' ? 'lang' : `modules/${where}/lang`, lang + '.json');

/* all files of one language, as one dictionary (plus how many codes sit in two of them) */
export function dictionary(lang) {
  const all = {};
  let twice = 0;
  for (const where of ['common', ...MODULES]) {
    const file = dictionaryFile(where, lang);
    if (!fs.existsSync(file)) continue;
    for (const [k, v] of Object.entries(JSON.parse(fs.readFileSync(file, 'utf8')))) { if (k in all) twice++; all[k] = v; }
  }
  return { all, twice };
}

const walk = dir => fs.readdirSync(dir, { withFileTypes: true }).flatMap(e =>
  e.isDirectory() ? (['bin', 'obj', 'lang', 'i18n', '__pycache__', 'web', 'wwwroot'].includes(e.name) ? [] : walk(path.join(dir, e.name))) : [path.join(dir, e.name)]);

/* which module a source file belongs to; what several share goes to "common" */
function owner(file) {
  const f = path.relative(root, file).replace(/\\/g, '/');
  const module = f.match(/^frontend\/src\/modules\/([^/]+)\//)?.[1];
  if (module) return module;
  if (f === 'frontend/src/lib/workflow.js') return 'auto';
  if (f === 'frontend/src/lib/changer.js' || f === 'ArikoBot.Web/Changer.cs' || f.startsWith('rust/voice/')) return 'changer';
  return 'common';
}
const note = (map, key, where) => map.set(key, map.has(key) && map.get(key) !== where ? 'common' : where);

export const pages = () => walk(src).filter(f => /\.(jsx?|mjs)$/.test(f));

/* code -> module, for every code a page names */
export function used() {
  const found = new Map();
  for (const file of pages())
    for (const m of fs.readFileSync(file, 'utf8').matchAll(/'([A-Z][A-Z0-9_]*)'/g)) note(found, m[1], owner(file));
  // the Rust window reads the same files; a code only it shows belongs to the shared one
  for (const code of nativeCodes()) if (!found.has(code)) found.set(code, 'common');
  for (const { code, file } of serverCodes()) note(found, code, owner(file));
  return found;
}
export const nativeCodes = () => walk(path.join(root, 'ui-native/src')).filter(f => f.endsWith('.rs'))
  .flatMap(f => [...fs.readFileSync(f, 'utf8').split('#[cfg(test)]')[0].matchAll(/"([A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+|[A-Z]{3,})"/g)].map(m => m[1]));

/* language codes named by the C# server beside Vietnamese sentences */
export function serverCodes() {
  const out = [];
  const cs = walk(path.join(root, 'ArikoBot.Web')).filter(f => f.endsWith('.cs'));
  for (const file of cs) {
    for (const line of fs.readFileSync(file, 'utf8').split('\n')) {
      if (/^\s*(\/\/|\/\*|\*)/.test(line)) continue;
      for (const m of line.matchAll(/"([A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+|READY|START|STOPPED|CANCELLED|WAITING)"/g)) {
        const code = m[1];
        if (/^(VT_|HF_|ARGOS_|EASYOCR_|TORCH_|TTS_|ORT_|OMP_|MKL_|CUDA_|HIP_|COQUI_|XDG_|GITHUB_|GH_|REFINE_|PYTHONIOENCODING|SYSTEM_|VBCABLE_|POST|GET|PUT|DELETE|PATCH|HEAD|OPTIONS|FINISHED|PUBLISHED|ERROR|EXPIRED|REELS|TEXT|VIDEO|ASCII|UTF|JSON|HTML|HTTP|HTTPS|UNC|OK|AI|ID|CPU|GPU|URL|API|CSV|SRT|VTT|ASS|TXT|CBZ|ZIP|PNG|JPG|WAV|MP3|MP4|ONNX|SAPI|XTTS|RVC|OCR|SEO|PKCE|S256|BOM|NULL)$/.test(code)) continue;
        const before = line.slice(Math.max(0, m.index - 24), m.index);
        if (/(?:Environment|GetEnvironmentVariable|Env)\s*[\[(]\s*$/.test(before)) continue;
        out.push({ code, file });
      }
    }
  }
  return out;
}

/* (code, normalized Vietnamese sentence) pairs emitted together in C# */
export function serverPairs() {
  const norm = (raw, interp) => {
    let n = 0, text = raw.replace(/\\n/g, '\n').replace(/\\"/g, '"').replace(/\\\\/g, '\\');
    if (interp) text = text.replace(/\{[^{}]*\}/g, () => `{${n++}}`);
    let k = text.trim();
    if (/[ :]$/.test(text) && !/\{\d+\}$/.test(k)) k += ' {9}';
    if (/^ /.test(text) && !/^\{\d+\}/.test(k)) k = '{8} ' + k;
    let i = 0;
    return k.replace(/\{\d+\}/g, () => `{${i++}}`);
  };
  const out = [];
  for (const file of walk(path.join(root, 'ArikoBot.Web')).filter(f => f.endsWith('.cs'))) {
    for (const line of fs.readFileSync(file, 'utf8').split('\n')) {
      if (/^\s*(\/\/|\/\*|\*)/.test(line)) continue;
      for (const m of line.matchAll(/\b(?:I18n\.(?:Of|Bad|Forbidden|NotFound|Conflict|TooMany)|SetStep|SetError)\("([A-Z][A-Z0-9_]*)",\s*(\$?)"((?:[^"\\]|\\.)*)"/g))
        out.push({ code: m[1], text: norm(m[3], !!m[2]), file });
      for (const m of line.matchAll(/\bI18n\.Reply\(\d+,\s*"([A-Z][A-Z0-9_]*)",\s*(\$?)"((?:[^"\\]|\\.)*)"/g))
        out.push({ code: m[1], text: norm(m[3], !!m[2]), file });
      for (const m of line.matchAll(/new \w*Exception\((\$?)"((?:[^"\\]|\\.)*)"[^)]*\)\.With\("([A-Z][A-Z0-9_]*)"/g))
        out.push({ code: m[3], text: norm(m[2], !!m[1]), file });
    }
  }
  return out;
}
export const asked = () => new Set(pages().flatMap(f => [...fs.readFileSync(f, 'utf8').matchAll(/\btx\('([A-Z0-9_]+)'/g)].map(m => m[1])));

/* Vietnamese sentence with {0}… for its values -> module, from what the server, Python and the engine can say */
export function spoken() {
  const found = new Map();
  let n = 0;
  const files = [...walk(path.join(root, 'ArikoBot.Web')).filter(f => f.endsWith('.cs')), ...walk(path.join(root, 'arikobot')).filter(f => f.endsWith('.py')),
    ...['rust/voice/src', 'rust/vtcore/src'].flatMap(d => walk(path.join(root, d))).filter(f => f.endsWith('.rs') && !f.endsWith('tests.rs'))];
  for (const file of files) {
    for (const line of fs.readFileSync(file, 'utf8').split('#[cfg(test)]')[0].split('\n')) {
      if (/^\s*(\/\/|#|\/\*|\*)/.test(line)) continue;
      for (const m of line.matchAll(/(\$@?|f)?"((?:[^"\\]|\\.)*)"/g)) {
        if (!VIETNAMESE.test(m[2])) continue;
        if (/\/\/ i18n: word list\s*$/.test(line)) continue; // stop words are data, nobody reads them
        let text = m[2].replace(/\\n/g, '\n').replace(/\\"/g, '"').replace(/\\\\/g, '\\');
        if (m[1] || file.endsWith('.rs')) text = text.replace(/\{[^{}]*\}/g, () => `{${n++}}`);
        let k = text.trim();
        // a text glued to a value by "+": the value becomes a placeholder
        if (/[ :]$/.test(text) && !/\{\d+\}$/.test(k)) k += ' {9}';
        if (/^ /.test(text) && !/^\{\d+\}/.test(k)) k = '{8} ' + k;
        let i = 0;
        k = k.replace(/\{\d+\}/g, () => `{${i++}}`);
        if (/\p{L}/u.test(k.replace(/\{\d+\}/g, ''))) note(found, k, owner(file));
      }
    }
  }
  return found;
}

/* the codes whose Vietnamese sentence the server, Python or the engines can say: frontend/src/i18n/said.json, the only
   sentences the UI looks up when Vietnamese text arrives (core.js setDictionary) */
export const saidFile = path.join(src, 'i18n/said.json');
export function said() {
  const sentences = spoken(), vi = dictionary('vi').all;
  return Object.keys(vi).filter(code => sentences.has(vi[code])).sort();
}
export const saidJson = () => '[\n' + said().map(c => JSON.stringify(c)).join(',\n') + '\n]\n';

/* rewrites every dictionary file from what all of them hold now */
export function sort() {
  const codes = used(), sentences = spoken(), vi = dictionary('vi').all;
  const place = code => {
    const said = sentences.get(vi[code]), shown = codes.get(code);
    return said && shown && said !== shown ? 'common' : shown ?? said;
  };
  for (const lang of SORT_LANGS) {
    const { all } = dictionary(lang);
    for (const where of ['common', ...MODULES]) {
      const part = Object.fromEntries(Object.keys(all).filter(k => place(k) === where).sort().map(k => [k, all[k]]));
      const file = dictionaryFile(where, lang);
      if (!Object.keys(part).length) { fs.rmSync(file, { force: true }); continue; }
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, JSON.stringify(part, null, 0).replace(/","/g, '",\n"') + '\n');
    }
  }
}

/* what a language lacks: codes of the pages, and sentences of the server with no code yet */
export function missing(lang) {
  const { all } = dictionary(lang), vi = dictionary('vi').all, words = new Set(Object.values(vi));
  return [...new Set([...asked(), ...Object.keys(vi)])].filter(c => !all[c]).concat([...spoken().keys()].filter(s => !words.has(s)));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  if (process.argv.includes('--sort')) sort();
  else if (process.argv.includes('--said')) fs.writeFileSync(saidFile, saidJson());
  else
    for (const lang of LANGS) {
      const m = missing(lang);
      console.log(lang, m.length, 'missing', JSON.stringify(m.slice(0, 80)));
      if (m.length) process.exitCode = 1;
    }
}

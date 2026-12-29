/* Every sentence of the interface has a code; lang/{vi,en,zh}.json (common and one per module) give the words. tx() is what
   the pages call. translate() is for what arrives from the server in Vietnamese: it finds the same sentence's code. */
// 2.0.1: Chinese is hidden (owner's order); lang/zh.json stays shipped and a saved 'zh' falls back to 'vi'
export const LANGUAGES = [['vi', 'Tiếng Việt'], ['en', 'English']];

let words = {};
let exact = null; // Vietnamese sentence -> the chosen language; null = Vietnamese itself
let patterns = [];
const cache = new Map();

const fill = (text, values) => text.replace(/\{(\d+)\}/g, (_, i) => values[i] ?? '');
const escape = s => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/* own: code -> text in the chosen language; vietnamese: code -> Vietnamese, null when that is the chosen one; said: the codes of
   what the server, Python and the voice engine can say (said.json). A page's own words come from tx() and are done: only a
   sentence that can arrive in Vietnamese is looked up, so a channel called "Thu" or "Lưu" keeps its name. Without said: all */
export function setDictionary(own, vietnamese, said) {
  cache.clear();
  words = own;
  const sentences = said && vietnamese && new Set(said.map(code => vietnamese[code]));
  const pairs = vietnamese && Object.entries(vietnamese).filter(([, vi]) => !sentences || sentences.has(vi)).map(([code, vi]) => [vi, own[code] ?? vi]);
  exact = pairs && new Map(pairs);
  patterns = !pairs ? [] : pairs.filter(([k]) => /\{\d+\}/.test(k)).map(([key, value]) => {
    const parts = key.split(/\{\d+\}/);
    const order = [...key.matchAll(/\{(\d+)\}/g)].map(m => +m[1]);
    return { re: new RegExp('^' + parts.map(escape).join('([\\s\\S]*?)') + '$'), order, value, weight: parts.join('').replace(/\s/g, '').length };
  }).filter(p => p.weight >= 2).sort((a, b) => b.weight - a.weight); // the most specific first
}

/* the sentence of a code with its values in place; with elements among them, a list React can draw */
export function tx(code, ...args) {
  const text = words[code] ?? code;
  if (!args.length) return text;
  const values = args.map(a => a === null || a === undefined || typeof a === 'boolean' ? '' : typeof a === 'number' ? String(a) : typeof a === 'string' ? translate(a) : a);
  if (values.every(v => typeof v === 'string')) return fill(text, values);
  return text.split(/\{(\d+)\}/).map((part, i) => {
    if (!(i % 2)) return part;
    const v = values[part];
    return v && typeof v === 'object' && !Array.isArray(v) && v.key === null ? { ...v, key: 'tx' + i } : v;
  });
}

/* two pieces already in the page's language glued with its punctuation (LABEL_VALUE "name: value", full-width in Chinese;
   SENTENCE_THEN one sentence after another). The pieces go in as they are, never looked up again as a sentence: a file or a
   channel called "Lưu" keeps its name. Strings give a string; with an element among them, a list React can draw */
export function glue(code, a, b) {
  const text = words[code] ?? code, pieces = [a, b];
  if (pieces.every(v => v === null || v === undefined || typeof v !== 'object')) return fill(text, pieces);
  return text.split(/\{(\d+)\}/).map((part, i) => {
    if (!(i % 2)) return part;
    const v = pieces[part];
    return v && typeof v === 'object' && !Array.isArray(v) && v.key === null ? { ...v, key: 'tx' + i } : v;
  });
}
export const named = (name, value) => glue('LABEL_VALUE', name, value);
/* items of one list ("a, b, c"; 、 in Chinese), and parts of one sentence ("step, 40%"; ， in Chinese); empty pieces are left out */
const chain = (code, pieces) => { const l = pieces.filter(p => p || p === 0); return l.length ? l.reduce((all, p) => glue(code, all, p)) : ''; };
export const listed = items => chain('LIST_NEXT', items);
export const along = (...parts) => chain('CLAUSE_NEXT', parts);
/* a sentence closed with the language's full stop ("。" in Chinese), and sentences one after another (no space between them in Chinese) */
export const sentence = text => text || text === 0 ? glue('SENTENCE_END', text) : '';
export const sentences = (...parts) => chain('SENTENCE_NEXT', parts);

/* a sentence from the server: prefer its language code when this dictionary knows it, else fall back to the text */
export function fromServer(code, args, fallback = '') {
  if (code && Object.hasOwn(words, code)) {
    const list = Array.isArray(args) ? args.map(a => a && typeof a === 'object' && 'code' in a ? fromServer(a.code, a.args, a.text) : a) : [];
    const needed = [...words[code].matchAll(/\{(\d+)\}/g)].reduce((m, x) => Math.max(m, +x[1] + 1), 0);
    if (list.length >= needed || !fallback) return tx(code, ...list);
  }
  return fallback ? translate(fallback) : '';
}

export function translate(text) {
  if (!exact || typeof text !== 'string') return text;
  const [, before, core, after] = text.match(/^(\s*)([\s\S]*?)(\s*)$/);
  if (!core) return text;
  let found = cache.get(core);
  if (found === undefined) {
    found = exact.get(core) ?? null;
    for (const p of found === null ? patterns : []) {
      const m = core.match(p.re);
      if (!m) continue;
      const values = [];
      p.order.forEach((n, i) => { values[n] = translate(m[i + 1]); });
      found = fill(p.value, values);
      break;
    }
    if (cache.size > 5000) cache.clear();
    cache.set(core, found);
  }
  return found === null ? text : before + found + after;
}

const MARK = /\u0001(\d+)\u0001/;
const textual = c => typeof c === 'string' || typeof c === 'number';

/* the children of one element as one sentence, so a translation may put its values and elements in another order */
export function translateChildren(children) {
  if (!Array.isArray(children)) return textual(children) ? translate(String(children)) : children;
  // {children} handed on by a component arrives as a list inside the list: translate that sentence first
  if (children.some(Array.isArray)) children = children.map(c => Array.isArray(c) ? translateChildren(c) : c);
  if (!children.some(c => typeof c === 'string')) return children;
  const elements = [];
  const joined = children.map(c => {
    if (textual(c)) return String(c);
    if (c === null || c === undefined || typeof c === 'boolean') return '';
    elements.push(c);
    return `\u0001${elements.length - 1}\u0001`;
  }).join('');
  const out = translate(joined);
  if (out === joined) return children.map(c => textual(c) ? translate(String(c)) : c);
  return out.split(new RegExp(MARK, 'g')).map((part, i) => i % 2 ? elements[+part] : part);
}

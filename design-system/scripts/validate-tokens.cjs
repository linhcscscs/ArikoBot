#!/usr/bin/env node
/* Validate the Ariko Bot UI v2 design tokens (task U0).
 * Checks: DTCG 3 layers + space + motion; 6 themes; WCAG AA >= 4.5:1 for
 * text/background and every button hover pair; themes.css/tokens.css hex
 * match tokens.json 1:1; every CSS var referenced in styles/ is defined;
 * styles.css is the 5-import entrypoint in the fixed order.
 * Exit 0 on success, 1 on any failure. No network, no dependencies. */
'use strict';
const fs = require('fs');
const path = require('path');

const ROOT = path.resolve(__dirname, '..', '..');
const TOKENS = path.join(ROOT, 'design-system', 'ariko-bot', 'tokens.json');
const STYLES_DIR = path.join(ROOT, 'frontend', 'src', 'styles');
const ENTRY = path.join(ROOT, 'frontend', 'src', 'styles.css');
const SRC = path.join(ROOT, 'frontend', 'src');

const THEMES = ['light', 'dark', 'cyber', 'cinema', 'contrast', 'simple'];
const failures = [];
const ok = (cond, msg) => { if (!cond) failures.push(msg); };

/* ---- DTCG alias resolution ---- */
function getPath(obj, p) { return p.split('.').reduce((o, k) => (o == null ? o : o[k]), obj); }
function resolveValue(raw, tokens, seen = new Set()) {
  if (typeof raw !== 'string') return raw;
  return raw.replace(/\{([^}]+)\}/g, (_, ref) => {
    if (seen.has(ref)) return `{${ref}}`;
    const node = getPath(tokens, ref);
    const val = node && node.$value !== undefined ? node.$value : undefined;
    if (val === undefined) return `{${ref}}`;
    seen.add(ref);
    return resolveValue(String(val), tokens, seen);
  });
}
function tokenConcrete(tokens, group, theme, name) {
  const node = theme ? getPath(tokens, `${group}.${theme}.${name}`) : getPath(tokens, `${group}.${name}`);
  if (!node || node.$value === undefined) return undefined;
  return resolveValue(String(node.$value), tokens);
}

/* ---- WCAG contrast ---- */
function hexToRgb(hex) {
  let h = hex.replace('#', '').trim();
  if (h.length === 3 || h.length === 4) h = h.split('').map(c => c + c).join('');
  if (h.length === 8) h = h.slice(0, 6); // ignore alpha for opaque text pairs
  if (h.length !== 6) return null;
  const n = parseInt(h, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}
function lum(rgb) {
  const [r, g, b] = rgb.map(v => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a, b) {
  const ra = hexToRgb(a), rb = hexToRgb(b);
  if (!ra || !rb) return null;
  const la = lum(ra), lb = lum(rb);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}
const normHex = h => { const rgb = hexToRgb(h); return rgb ? '#' + rgb.map(v => v.toString(16).padStart(2, '0')).join('') : null; };

/* ---- CSS parsing helpers ---- */
function walkCss(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walkCss(p, out);
    else if (e.name.endsWith('.css')) out.push(p);
  }
  return out;
}
function parseDecls(text) {
  const map = {};
  const re = /(--[A-Za-z0-9-]+)\s*:\s*([^;{}]+);/g;
  let m;
  while ((m = re.exec(text))) map[m[1]] = m[2].trim();
  return map;
}
function themeBlocks(text) {
  const blocks = {};
  const re = /:root\[data-theme=["']?([a-z]+)["']?\]\s*\{([^}]*)\}/g;
  let m;
  while ((m = re.exec(text))) blocks[m[1]] = parseDecls(m[2]);
  return blocks;
}
function resolveCssVar(raw, themeMap, primMap, depth = 0) {
  if (raw == null || depth > 8) return null;
  const v = raw.trim();
  if (/^#[0-9a-fA-F]{3,8}$/.test(v)) return normHex(v);
  const m = v.match(/^var\(\s*(--[A-Za-z0-9-]+)\s*(?:,[^)]*)?\)$/);
  if (m) {
    const name = m[1];
    const key = name.replace(/^--/, '');
    if (primMap[name] !== undefined) return resolveCssVar(primMap[name], themeMap, primMap, depth + 1);
    if (themeMap[key] !== undefined) return resolveCssVar(themeMap[key], themeMap, primMap, depth + 1);
  }
  return null;
}

/* ===================== run ===================== */
const tokens = JSON.parse(fs.readFileSync(TOKENS, 'utf8'));

/* 1. layers + groups */
for (const g of ['primitive', 'semantic', 'component', 'space', 'motion']) ok(tokens[g], `tokens.json missing group "${g}"`);
ok(tokens.primitive && tokens.primitive.color, 'tokens.json missing primitive.color (layer 1)');
ok(tokens.component && Object.keys(tokens.component).length, 'tokens.json missing component tokens (layer 3)');

/* 2. six themes */
for (const t of THEMES) ok(tokens.semantic && tokens.semantic[t], `tokens.json semantic missing theme "${t}"`);

/* 3. contrast pairs per theme */
const PAIRS = [['text', 'bg'], ['text', 'panel'], ['mute', 'panel'], ['on-accent', 'accent'], ['on-accent', 'accent2'], ['on-err', 'err'], ['text', 'sel'], ['ok', 'okbg'], ['err', 'errbg'], ['warn', 'warnbg'], ['run', 'runbg']];
for (const t of THEMES) {
  for (const [fg, bg] of PAIRS) {
    const fgc = tokenConcrete(tokens, 'semantic', t, fg);
    const bgc = tokenConcrete(tokens, 'semantic', t, bg);
    const ratio = contrast(fgc, bgc);
    ok(ratio != null && ratio >= 4.5, `contrast ${t} ${fg}/${bg} = ${ratio == null ? '?' : ratio.toFixed(2)} (< 4.5 or unparseable: ${fgc} / ${bgc})`);
  }
}

/* 4. CSS files present + entrypoint order */
const EXPECTED = ['tokens.css', 'themes.css', 'base.css', 'layout.css', 'components.css'];
for (const f of EXPECTED) ok(fs.existsSync(path.join(STYLES_DIR, f)), `missing styles/${f}`);
const entry = fs.readFileSync(ENTRY, 'utf8');
const imports = [...entry.matchAll(/@import\s+["']\.\/styles\/([a-z]+\.css)["']/g)].map(m => m[1]);
ok(JSON.stringify(imports) === JSON.stringify(EXPECTED), `styles.css import order wrong: ${imports.join(', ')}`);

/* 5. themes.css / tokens.css hex match tokens.json */
const themesCss = fs.readFileSync(path.join(STYLES_DIR, 'themes.css'), 'utf8');
const tokensCss = fs.readFileSync(path.join(STYLES_DIR, 'tokens.css'), 'utf8');
const blocks = themeBlocks(themesCss);
for (const t of THEMES.slice(1)) ok(blocks[t], `themes.css missing :root[data-theme=${t}] block`);
const rootDecls = parseDecls(tokensCss);
const primMap = {};
for (const [k, v] of Object.entries(rootDecls)) if (k.startsWith('--p-')) primMap[k] = v;
const lightMap = {};
for (const [k, v] of Object.entries(rootDecls)) if (!k.startsWith('--p-')) lightMap[k.replace(/^--/, '')] = v;

const COLOR_TOKENS = ['bg', 'panel', 'panel2', 'line', 'line2', 'text', 'mute', 'accent', 'accent2', 'on-accent', 'sel', 'ok', 'okbg', 'err', 'errbg', 'on-err', 'warn', 'warnbg', 'run', 'runbg', 'cue', 'ink', 'rail', 'rail-text', 'rail-on', 'rail-mark', 'colbg'];
function checkTheme(t, cssMap) {
  const themeMap = {};
  for (const [k, v] of Object.entries(cssMap)) themeMap[k.replace(/^--/, '')] = v;
  for (const name of COLOR_TOKENS) {
    const expected = normHex(tokenConcrete(tokens, 'semantic', t, name) || '');
    const actual = resolveCssVar(cssMap['--' + name], themeMap, primMap);
    if (expected && actual) ok(expected === actual, `hex mismatch ${t}.${name}: css ${actual} != tokens ${expected}`);
    else if (expected && !actual) failures.push(`cannot resolve css ${t}.${name} = ${cssMap['--' + name]}`);
  }
  for (const dim of ['r', 'rc']) {
    const expected = tokenConcrete(tokens, 'semantic', t, dim);
    const actual = (cssMap['--' + dim] || '').trim();
    if (expected) ok(expected === actual, `dimension mismatch ${t}.${dim}: css "${actual}" != tokens "${expected}"`);
  }
}
checkTheme('light', lightMapToDecls(lightMap));
function lightMapToDecls(m) { const o = {}; for (const [k, v] of Object.entries(m)) o['--' + k] = v; return o; }
for (const t of THEMES.slice(1)) if (blocks[t]) checkTheme(t, blocks[t]);

/* 6. every var referenced in styles/ is defined somewhere in src CSS
      (or set inline by JSX: --c on workflow nodes) */
const INLINE_VARS = new Set(['--c']);
const defined = new Set(INLINE_VARS);
for (const f of walkCss(SRC)) for (const k of Object.keys(parseDecls(fs.readFileSync(f, 'utf8')))) defined.add(k);
const referenced = new Set();
for (const f of EXPECTED.map(x => path.join(STYLES_DIR, x))) {
  const txt = fs.readFileSync(f, 'utf8');
  for (const m of txt.matchAll(/var\(\s*(--[A-Za-z0-9-]+)/g)) referenced.add(m[1]);
}
for (const r of referenced) ok(defined.has(r), `CSS var ${r} referenced in styles/ but never defined`);

/* ---- report ---- */
if (failures.length) {
  console.error(`validate-tokens: ${failures.length} problem(s):`);
  for (const f of failures) console.error('  - ' + f);
  process.exit(1);
}
console.log(`validate-tokens: OK — 3 layers, ${THEMES.length} themes, ${PAIRS.length * THEMES.length} contrast pairs >= 4.5:1, ${referenced.size} CSS vars resolved, hex 1:1 with tokens.json.`);
process.exit(0);
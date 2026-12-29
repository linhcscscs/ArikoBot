/* Income/expense book: amounts are decimal strings ("1234567.5", at most 4 decimals), summed as BigInt in 1/10000 units, never as floats. */
const SCALE = 4, UNIT = 10n ** BigInt(SCALE);

/* "1.234.567", "1,234,567.50", "1 234 567", "12,5" -> "1234567" | "1234567.5" | "12.5"; null when it is not a positive amount.
   Typed text: a lone "1.234" or "1,234" (one separator, exactly 3 digits, 1-3 digit head) reads as thousands, as vi users write it.
   stored = the text came from the app itself (its CSV, an edit form it filled): the app's own form "123.456" is then 123.456 as is. */
const CANON = /^[0-9]{1,12}(\.[0-9]{1,4})?$/;
export function parseAmount(text, stored = false) {
  const s = String(text ?? '').replace(/[\s\u00a0\u202f]/g, '');
  if (!/^[0-9.,]+$/.test(s) || !/[0-9]/.test(s)) return null;
  const seps = [...s].filter(c => c === '.' || c === ',');
  let int = s, frac = '';
  if (seps.length) {
    const last = Math.max(s.lastIndexOf('.'), s.lastIndexOf(',')), sep = s[last];
    const thousands = !(stored && CANON.test(s)) && new Set(seps).size === 1 && (seps.length > 1 || (s.length - last - 1 === 3 && /^[1-9][0-9]{0,2}$/.test(s.slice(0, last))));
    const group = thousands ? sep : sep === '.' ? ',' : '.';
    if (!thousands) { int = s.slice(0, last); frac = s.slice(last + 1); if (!/^[0-9]{1,4}$/.test(frac)) return null; }
    if (!/^[0-9]+$/.test(int) && !new RegExp('^[0-9]{1,3}(\\' + group + '[0-9]{3})+$').test(int)) return null;
    int = int.split(group).join('');
  }
  int = int.replace(/^0+(?=[0-9])/, '');
  frac = frac.replace(/0+$/, '');
  if (int.length > 12 || /^0*$/.test(int + frac)) return null;
  return frac ? int + '.' + frac : int;
}

const toUnits = a => { const [i, f = ''] = a.split('.'); return BigInt(i) * UNIT + BigInt(f.padEnd(SCALE, '0')); };
export const fromUnits = n => {
  const neg = n < 0n, v = neg ? -n : n, f = String(v % UNIT).padStart(SCALE, '0').replace(/0+$/, '');
  return (neg ? '-' : '') + String(v / UNIT) + (f ? '.' + f : '');
};
/* 1234567.5 -> "1,234,567.5" */
export const show = a => a.replace(/^(-?)([0-9]+)/, (_, sign, i) => sign + i.replace(/\B(?=([0-9]{3})+(?![0-9]))/g, ','));

export const month = e => e.date.slice(0, 7);
export const channelOf = e => e.channel || '';

/* thu / chi / con lai for each (key, currency), sorted by key then currency; key is a function of the entry */
export function totalsBy(entries, key) {
  const rows = new Map();
  for (const e of entries) {
    const id = key(e) + '\u0000' + e.currency;
    const r = rows.get(id) || { key: key(e), currency: e.currency, thu: 0n, chi: 0n };
    r[e.kind === 'in' ? 'thu' : 'chi'] += toUnits(e.amount);
    rows.set(id, r);
  }
  return [...rows.values()].sort((a, b) => a.key.localeCompare(b.key) || a.currency.localeCompare(b.currency))
    .map(r => ({ key: r.key, currency: r.currency, thu: fromUnits(r.thu), chi: fromUnits(r.chi), left: fromUnits(r.thu - r.chi) }));
}

export const filterEntries = (list, { from = '', to = '', channel = '', kind = '' } = {}) => list.filter(e =>
  (!from || e.date >= from) && (!to || e.date <= to) && (!channel || e.channel === channel) && (!kind || e.kind === kind));

/* ---- CSV: UTF-8 with BOM so Excel reads Vietnamese; a cell starting with = + - @ would run as a formula, so it gets a leading ' ---- */
const HEAD = ['date', 'kind', 'amount', 'currency', 'channel', 'category', 'note'];
const FORMULA_LIKE = /^'*[=+\-@\t\r]/; // also "'=x" typed by the user, so the import's one-quote strip gives it back unchanged
const cell = s => '"' + (FORMULA_LIKE.test(s) ? "'" : '') + s.replace(/"/g, '""') + '"';
export const toCsv = entries => '\ufeff' + HEAD.join(',') + '\r\n' + entries.map(e =>
  [e.date, e.kind === 'in' ? 'thu' : 'chi', e.amount, e.currency, e.channel, e.category, e.note].map(v => cell(String(v ?? ''))).join(',') + '\r\n').join('');

/* rows of cells; quotes, doubled quotes, CRLF, LF or CR, a BOM. lines gets the file line each row starts on (a quoted cell may span lines; blank lines are skipped) */
export function readCsv(text, sep = ',', lines = []) {
  const rows = [];
  let row = [], cur = '', quoted = false, any = false, ln = 1, start = 1;
  const s = text.replace(/^\ufeff/, '');
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (quoted) {
      if (c === '"') { if (s[i + 1] === '"') { cur += '"'; i++; } else quoted = false; } else cur += c;
      if (c === '\n' || (c === '\r' && s[i + 1] !== '\n')) ln++;
      continue;
    }
    if (c === '"') { quoted = true; any = true; }
    else if (c === sep) { row.push(cur); cur = ''; any = true; }
    else if (c === '\n' || c === '\r') { if (c === '\r' && s[i + 1] === '\n') i++; if (any || cur) { row.push(cur); rows.push(row); lines.push(start); } row = []; cur = ''; any = false; start = ++ln; }
    else { cur += c; any = true; }
  }
  if (any || cur) { row.push(cur); rows.push(row); lines.push(start); }
  return rows;
}

/* bytes of a CSV file: UTF-8, else the ANSI code page Excel uses on a Vietnamese Windows (cp1258, whose tone marks come apart, so NFC) */
export function decodeCsv(bytes) {
  try { return new TextDecoder('utf-8', { fatal: true }).decode(bytes); } catch { return new TextDecoder('windows-1258').decode(bytes).normalize('NFC'); }
}

/* the delimiter seen most in the first line outside quotes, as Csv.Delimiter in Products.cs; a tie or none is "," */
function delimiter(s) {
  const n = { ',': 0, ';': 0, '\t': 0 };
  let q = false;
  for (const c of s.split(/\r\n|\r|\n/, 1)[0]) { if (c === '"') q = !q; else if (!q && c in n) n[c]++; }
  return Object.keys(n).reduce((a, b) => (n[b] > n[a] ? b : a));
}

export function parseDate(text) {
  const t = String(text ?? '').trim();
  const iso = t.match(/^(\d{4})-(\d{2})-(\d{2})$/), vn = t.match(/^(\d{1,2})\/(\d{1,2})\/(\d{4})$/);
  const [y, mo, d] = iso ? [+iso[1], +iso[2], +iso[3]] : vn ? [+vn[3], +vn[2], +vn[1]] : [];
  if (!y) return null;
  const dt = new Date(Date.UTC(y, mo - 1, d));
  return dt.getUTCFullYear() === y && dt.getUTCMonth() === mo - 1 && dt.getUTCDate() === d ? `${y}-${String(mo).padStart(2, '0')}-${String(d).padStart(2, '0')}` : null;
}

/* the app's own CSV (also re-saved by Excel: ";" or tab, a "sep=;" first line) back into entries; { rows, bad: [file line numbers] }
   — a line that cannot be read is listed, never guessed */
export function fromCsv(text) {
  const s = text.replace(/^\ufeff/, ''), hint = s.match(/^sep=(.)[ \t]*(\r\n|\r|\n|$)/);
  const lines = [], [head, ...body] = readCsv(hint ? s.slice(hint[0].length) : s, hint ? hint[1] : delimiter(s), lines);
  const at = i => (lines[i] ?? 1) + (hint ? 1 : 0);
  if (!head || HEAD.some((h, i) => (head[i] || '').trim().toLowerCase() !== h)) return { rows: [], bad: [at(0)] };
  const rows = [], bad = [];
  const plain = s => (s[0] === "'" && FORMULA_LIKE.test(s.slice(1)) ? s.slice(1) : s);
  body.forEach((c, i) => {
    const date = parseDate(c[0]), kind = { thu: 'in', in: 'in', chi: 'out', out: 'out' }[(c[1] || '').trim().toLowerCase()];
    const amount = parseAmount(c[2], true), currency = (c[3] || '').trim().toUpperCase();
    if (!date || !kind || !amount || !/^[A-Z]{3}$/.test(currency)) return bad.push(at(i + 1));
    rows.push({ id: '', date, kind, amount, currency, channel: plain(c[4] || ''), category: plain(c[5] || ''), note: plain(c[6] || '') });
  });
  return { rows, bad };
}

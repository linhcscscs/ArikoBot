/* Link-in-bio page: buildBio(definition) is a pure function giving ONE self-contained index.html (inline CSS, no script, no outside request). */
import { tx } from '../i18n/core.js';

export const LOOKS = ['light', 'dark', 'accent', 'large'];
export const MAX_AVATAR = 150_000, MAX_THUMB = 40_000; // bytes of the picture itself
export const DEFAULT = () => ({ title: '', intro: '', avatar: '', look: 'light', accent: '#0a7a5a', disclosureOn: true, disclosure: tx('BIO_DEFAULT_DISCLOSURE'), links: [] });

export const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);

/* only http(s); everything else (javascript:, data:, file:, "//x", spaces, control characters) is refused. Returns the address or ''. */
export function safeUrl(u) {
  const t = String(u ?? '').trim();
  if (!t || t.length > 2000 || /[\s\u0000-\u001f\u007f]/.test(t)) return '';
  try { const x = new URL(t); return x.protocol === 'http:' || x.protocol === 'https:' ? x.href : ''; } catch { return ''; }
}

/* a base64 png / jpeg / gif / webp whose first bytes really are that format and whose size is within the cap; else '' */
const MAGIC = { png: [0x89, 0x50, 0x4e, 0x47], jpeg: [0xff, 0xd8, 0xff], gif: [0x47, 0x49, 0x46, 0x38], webp: [0x52, 0x49, 0x46, 0x46] };
export function dataImage(uri, max) {
  const m = /^data:image\/(png|jpeg|gif|webp);base64,([A-Za-z0-9+/]+={0,2})$/.exec(String(uri ?? ''));
  if (!m || m[2].length * 3 / 4 > max + 3) return '';
  let head;
  try { head = atob(m[2].slice(0, 16)); } catch { return ''; }
  if (!MAGIC[m[1]].every((b, i) => head.charCodeAt(i) === b)) return '';
  if (m[1] === 'webp' && head.slice(8, 12) !== 'WEBP') return '';
  return uri;
}

/* WCAG 2 contrast */
const lum = hex => { const c = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255).map(v => v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4); return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]; };
export const contrast = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
export const isColor = c => /^#[0-9a-fA-F]{6}$/.test(String(c ?? ''));
/* black or white text, whichever reads better on this colour (always at least 4.5:1) */
export const textOn = bg => contrast(bg, '#000000') >= contrast(bg, '#ffffff') ? '#000000' : '#ffffff';

/* page colour, text, button colour, button text, border */
function palette(look, accent) {
  if (look === 'dark') return { bg: '#111111', fg: '#f5f5f5', btn: '#262626', btnFg: '#f5f5f5', line: '#595959' };
  if (look === 'accent') return { bg: accent, fg: textOn(accent), btn: '#ffffff', btnFg: '#111111', line: textOn(accent) };
  if (look === 'large') return { bg: '#ffffff', fg: '#111111', btn: accent, btnFg: textOn(accent), line: accent };
  return { bg: '#ffffff', fg: '#111111', btn: '#f2f2f2', btnFg: '#111111', line: '#767676' };
}

export function buildBio(def = {}) {
  const look = LOOKS.includes(def.look) ? def.look : 'light';
  const accent = isColor(def.accent) ? def.accent.toLowerCase() : '#0a7a5a';
  const p = palette(look, accent), big = look === 'large';
  const avatar = dataImage(def.avatar, MAX_AVATAR);
  const title = String(def.title ?? '').trim().slice(0, 120), intro = String(def.intro ?? '').trim().slice(0, 500);
  const links = (Array.isArray(def.links) ? def.links : []).filter(l => l && l.on !== false).slice(0, 100).map(l => ({ url: safeUrl(l.url), l })).filter(x => x.url).map(({ url, l }) => {
    const label = String(l.label ?? '').trim().slice(0, 120) || url, note = String(l.note ?? '').trim().slice(0, 200), img = dataImage(l.image, MAX_THUMB);
    return `<li><a href="${esc(url)}" rel="sponsored noopener" target="_blank">${img ? `<img src="${img}" alt="" width="40" height="40">` : ''}<span><b>${esc(label)}</b>${note ? `<small>${esc(note)}</small>` : ''}</span></a></li>`;
  });
  const disclosure = def.disclosureOn === false ? '' : String(def.disclosure ?? '').trim().slice(0, 500);
  const lang = /^[a-z]{2}$/.test(def.lang) ? def.lang : 'vi';
  const css = `*{box-sizing:border-box}body{margin:0;background:${p.bg};color:${p.fg};font:16px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif}`
    + `main{max-width:520px;margin:0 auto;padding:32px 16px 48px;text-align:center}h1{font-size:24px;margin:12px 0 4px}p{margin:0 0 20px}`
    + `.av{width:96px;height:96px;border-radius:50%;object-fit:cover}ul{list-style:none;margin:0;padding:0;display:grid;gap:${big ? 16 : 12}px}`
    + `a{display:flex;align-items:center;gap:12px;text-align:left;text-decoration:none;color:${p.btnFg};background:${p.btn};border:2px solid ${p.line};border-radius:${big ? 16 : 10}px;padding:${big ? '20px 18px' : '12px 14px'};min-height:48px;font-size:${big ? 18 : 16}px}`
    + `a:focus-visible{outline:3px solid ${p.fg};outline-offset:3px}a img{border-radius:8px;object-fit:cover;flex:none}a span{display:block;flex:1;min-width:0;overflow-wrap:anywhere}a small{display:block;font-size:14px;font-weight:400}`
    + `footer{margin-top:28px;font-size:14px}`;
  return `<!doctype html>\n<html lang="${lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">`
    + `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'"><meta name="referrer" content="no-referrer">`
    + `<title>${esc(title || 'Links')}</title><style>${css}</style></head><body><main>`
    + (avatar ? `<img class="av" src="${avatar}" alt="">` : '') + (title ? `<h1>${esc(title)}</h1>` : '') + (intro ? `<p>${esc(intro)}</p>` : '')
    + `<ul>${links.join('')}</ul>` + (disclosure ? `<footer>${esc(disclosure)}</footer>` : '') + `</main></body></html>\n`;
}

/* The subtitle card's fonts: the machine's families and the user's own in data/fonts/ (FontsController).
   Listing is open on the LAN; importing, deleting and opening the folder need the owner at this machine.
   Imported families are declared as @font-face so the live preview draws the real imported face. */
import { api } from './api.js';

/* { fonts: [{ name, vi, recommended, custom, files? }], customDir } — customDir is told to this machine only */
export const loadFonts = (refresh = false) => api('/api/fonts' + (refresh ? '?refresh=1' : ''));

/* multipart upload of 1..10 .ttf/.otf/.ttc files -> { added: [{file,name,vi}], skipped: [{file,name}], fonts } */
export async function importFonts(files) {
  const fd = new FormData();
  for (const f of files) fd.append('files', f);
  return api('/api/fonts', { body: fd });
}

export const deleteFont = file => api(`/api/fonts/${encodeURIComponent(file)}`, { method: 'DELETE' });
export const openFontFolder = () => api('/api/fonts/open-folder', { method: 'POST' });

/* the weight a file name promises — the preview picks the right face of an imported family by it.
   A style word only counts when no letter rides in front of it: "Highlight-Regular" is not a Light face
   and "Twilight" is not either, while "-BoldItalic" and "semibold" still say what they are (V review V5). */
const faceOf = file => {
  const n = file.toLowerCase();
  const italic = /italic|oblique/.test(n);
  const at = /(^|[^a-z])(thin|hairline|extralight|ultralight|light|medium|semibold|demibold|extrabold|ultrabold|bold|heavy|black)(?=[^a-z]|$|italic|oblique)/;
  const kind = (n.match(at) || [])[2];
  const weight = kind === 'thin' || kind === 'hairline' ? 100 : kind === 'extralight' || kind === 'ultralight' ? 200
    : kind === 'light' ? 300 : kind === 'medium' ? 500 : kind === 'semibold' || kind === 'demibold' ? 600
      : kind === 'extrabold' || kind === 'ultrabold' ? 800 : kind === 'bold' ? 700 : kind === 'heavy' || kind === 'black' ? 900 : 400;
  return { weight, style: italic ? 'italic' : 'normal' };
};
/* the classic format hints every browser knows; a .ttc carries none (the browser sniffs it — a MIME hint
   like "font/ttf" works on current Edge but an older LAN browser would skip the face: V recheck V1) */
const hintOf = file => /\.(otf)$/i.test(file) ? ' format("opentype")' : /\.(ttc)$/i.test(file) ? '' : ' format("truetype")';

/* the @font-face rules of the imported families (system families need none — the browser has them); pure so a test can read it */
export const fontFaceCss = fonts => (fonts || []).filter(f => f.custom).flatMap(f => (f.files || []).map(file => {
  const { weight, style } = faceOf(file);
  return `@font-face{font-family:"${f.name.replace(/["\\]/g, '')}";src:url("/api/fonts/file/${encodeURIComponent(file)}")${hintOf(file)};font-weight:${weight};font-style:${style};font-display:swap}`;
})).join('\n');

/* (re)write the one <style> the preview and the review panel draw imported families from */
export function applyFontFaces(fonts) {
  let el = document.getElementById('vt-sub-fonts');
  if (!el) { el = document.createElement('style'); el.id = 'vt-sub-fonts'; document.head.appendChild(el); }
  el.textContent = fontFaceCss(fonts);
}

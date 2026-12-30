/* Thumbnail output canvas card: renders the cover image at exact output size, supports drag & arrow-key positioning. */
import { tx } from '../../../i18n/core.js';
import { useEffect, useRef } from 'react';
import { Button, Card, Check, ErrorBanner, Field, Msg, Select } from '../../../components/ui.jsx';
import { I } from '../../../shell/Icon.jsx';
import { LOGO_SPOTS } from '../video/LogoPicker.jsx';
import { SIZES, coverRect, layoutBlock, moveBlock } from '../../../lib/thumbnail.js';
import { thumbSlider } from './ThumbnailTextPanel.jsx';

const FONT = '"Segoe UI", "Segoe UI Variable Text", "Microsoft YaHei", "Yu Gothic", "Noto Sans CJK SC", system-ui, sans-serif';
const measureCtx = document.createElement('canvas').getContext('2d');
const measure = (t, size) => { measureCtx.font = `bold ${size}px ${FONT}`; return measureCtx.measureText(t).width; };
const rgba = (hex, a) => { const n = parseInt(hex.slice(1), 16); return `rgba(${n >> 16},${(n >> 8) & 255},${n & 255},${a})`; };
const sizeLabel = k => ({ yt: tx('THUMB_SIZE_YT'), vertical: tx('THUMB_SIZE_VERTICAL'), square: tx('THUMB_SIZE_SQUARE') })[k];

function paint(canvas, frame, w, h, pan, blocks, logo) {
  canvas.width = w; canvas.height = h;
  const g = canvas.getContext('2d');
  g.fillStyle = '#000'; g.fillRect(0, 0, w, h);
  if (frame) { const r = coverRect(frame.width, frame.height, w, h, pan.x, pan.y); g.drawImage(frame, r.dx, r.dy, r.dw, r.dh); }
  if (logo) {
    const lw = w * 0.18, lh = lw * logo.img.naturalHeight / logo.img.naturalWidth, m = Math.round(Math.min(w, h) * 0.05);
    g.drawImage(logo.img, logo.pos.endsWith('l') ? m : w - m - lw, logo.pos.startsWith('t') ? m : h - m - lh, lw, lh);
  }
  return blocks.map(b => {
    if (!b.text.trim()) return null;
    const L = layoutBlock(b, w, h, measure);
    if (b.band) { const pad = L.size * 0.3; g.fillStyle = rgba(b.bandColor, b.bandOpacity); g.fillRect(0, L.y0 - pad, w, L.bh + 2 * pad); }
    g.font = `bold ${L.size}px ${FONT}`; g.textAlign = b.align; g.textBaseline = 'middle';
    g.lineJoin = 'round'; g.miterLimit = 2; g.lineWidth = L.size * b.outline; g.strokeStyle = b.outlineColor; g.fillStyle = b.color;
    L.lines.forEach((line, i) => { const y = L.y0 + L.lh * (i + 0.5); if (b.outline > 0) g.strokeText(line, b.x * w, y); g.fillText(line, b.x * w, y); });
    return L;
  });
}

export default function ThumbnailCanvas({
  canvasRef, frame, w, h, sizeKey, setSizeKey, pan, setPan, format, setFormat,
  blocks, setBlocks, sel, setSel, onPatch, logoOn, setLogoOn, logo, logoPos, setLogoPos,
  jobId, local, saving, msg, saved, onSave, onDownload,
}) {
  const layouts = useRef([]), drag = useRef(null);
  const b = blocks[sel] || blocks[0];

  useEffect(() => {
    if (canvasRef.current) layouts.current = paint(canvasRef.current, frame, w, h, pan, blocks, logoOn && logo ? { img: logo.img, pos: logoPos } : null);
  }, [canvasRef, frame, w, h, pan, blocks, logoOn, logo, logoPos]);

  const at = e => { const r = canvasRef.current.getBoundingClientRect(); return [(e.clientX - r.left) * w / r.width, (e.clientY - r.top) * h / r.height]; };
  const onDown = e => {
    const [x, y] = at(e);
    const hit = layouts.current.findLastIndex(L => L && x >= L.x0 - 10 && x <= L.x0 + L.bw + 10 && y >= L.y0 - 10 && y <= L.y0 + L.bh + 10);
    if (hit >= 0) setSel(hit);
    drag.current = { x, y, hit, pan, b: blocks[hit] };
    e.currentTarget.setPointerCapture(e.pointerId);
  };
  const onMove = e => {
    const d = drag.current;
    if (!d) return;
    const [x, y] = at(e);
    if (d.hit >= 0) setBlocks(bs => bs.map((o, i) => i === d.hit ? moveBlock(o, d.b.x + (x - d.x) / w, d.b.y + (y - d.y) / h, w, h) : o));
    else if (frame) {
      const r = coverRect(frame.width, frame.height, w, h);
      setPan({ x: r.dw > w ? Math.min(1, Math.max(0, d.pan.x + (x - d.x) / (w - r.dw))) : d.pan.x, y: r.dh > h ? Math.min(1, Math.max(0, d.pan.y + (y - d.y) / (h - r.dh))) : d.pan.y });
    }
  };
  const onKey = e => {
    const step = e.shiftKey ? 0.05 : 0.01, dir = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    if (!dir || !b) return;
    e.preventDefault();
    onPatch(moveBlock(b, b.x + dir[0] * step, b.y + dir[1] * step, w, h));
  };

  return <Card title={tx('THUMB_OUTPUT')}>
    <div className="grid">
      <Field label={tx('THUMB_SIZE')}><Select id="th-pic-size" value={sizeKey} onChange={setSizeKey} options={Object.keys(SIZES).map(k => [k, sizeLabel(k)])} /></Field>
      {thumbSlider('th-pan-x', tx('THUMB_CROP_X'), pan.x, 0, 1, 0.01, x => setPan(p => ({ ...p, x })))}
      {thumbSlider('th-pan-y', tx('THUMB_CROP_Y'), pan.y, 0, 1, 0.01, y => setPan(p => ({ ...p, y })))}
      <Field label={tx('THUMB_FORMAT')}><Select id="th-format" value={format} onChange={setFormat} options={[['png', 'PNG'], ['jpeg', 'JPEG']]} /></Field>
    </div>
    <Check checked={logoOn} onChange={setLogoOn} id="th-logo">{tx('THUMB_LOGO')}</Check>
    {logoOn && logo === false && <p className="hint">{tx('THUMB_LOGO_NONE')}</p>}
    {logoOn && logo && <Field label={tx('THUMB_LOGO_SPOT')}><Select id="th-logo-pos" value={logoPos} onChange={setLogoPos} options={LOGO_SPOTS().slice(1)} /></Field>}
    <canvas ref={canvasRef} id="th-canvas" tabIndex={0} role="application" aria-label={tx('THUMB_PREVIEW')} onKeyDown={onKey} onPointerDown={onDown} onPointerMove={onMove}
      onPointerUp={() => { drag.current = null; }} onPointerCancel={() => { drag.current = null; }}
      style={{ display: 'block', maxWidth: '100%', maxHeight: 460, margin: '12px 0', borderRadius: 8, border: '1px solid var(--line)', touchAction: 'none', cursor: 'move' }} />
    <p className="hint">{tx('THUMB_HELP', w, h)}</p>
    <div className="actions" style={{ justifyContent: 'flex-start', marginTop: 10 }}>
      <Button variant="accent" id="th-save" disabled={!jobId || !frame || !!local} busy={saving} onClick={onSave}>{tx('THUMB_SAVE')}</Button>
      <Button id="th-download" icon={I.download} disabled={!frame} onClick={onDownload}>{tx('THUMB_DOWNLOAD')}</Button>
    </div>
    {local && <p className="hint">{tx('THUMB_LOCAL_ONLY_DOWNLOAD')}</p>}
    {msg && !msg.ok ? <ErrorBanner error={msg.text} /> : <Msg msg={msg} />}
    {saved && <p className="hint"><a id="th-saved" href={saved.url} download>{tx('THUMB_SAVED_LINK')}</a></p>}
  </Card>;
}

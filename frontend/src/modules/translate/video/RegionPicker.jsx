/* Drag a box over the picture: only text inside it is read and replaced. Value: "x,y,w,h" as fractions of the frame, '' = all. */
import { tx } from '../../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';

export default function RegionPicker({ file, value, onChange }) {
  const [url, setUrl] = useState('');
  const [drag, setDrag] = useState(null); // [x0, y0] while drawing
  const video = useRef(null);
  useEffect(() => {
    if (!file) return setUrl('');
    const u = URL.createObjectURL(file);
    setUrl(u);
    return () => URL.revokeObjectURL(u);
  }, [file]);

  const point = e => {
    const b = e.currentTarget.getBoundingClientRect(), clamp = n => Math.min(1, Math.max(0, n));
    return [clamp((e.clientX - b.left) / b.width), clamp((e.clientY - b.top) / b.height)];
  };
  const move = e => {
    if (!drag) return;
    const [x, y] = point(e), w = Math.abs(x - drag[0]), h = Math.abs(y - drag[1]);
    if (w > 0.02 && h > 0.02) onChange([Math.min(x, drag[0]), Math.min(y, drag[1]), w, h].map(n => n.toFixed(3)).join(','));
  };
  const box = value ? value.split(',').map(n => n * 100 + '%') : null;

  return <div style={{ marginTop: 14 }}>
    <label className="f">{tx('TEXT_AREA_TRANSLATE_DRAG_FRAME_NONE')}</label>
    <div style={{ position: 'relative', maxWidth: 560 }}>
      {url ? <video ref={video} src={url} muted preload="metadata" style={{ marginTop: 0, display: 'block' }} onLoadedMetadata={e => { e.target.currentTime = e.target.duration / 4; }} />
        : <div style={{ aspectRatio: '16 / 9', background: 'var(--bg)', border: '1px dashed var(--line)', borderRadius: 10 }} />}
      <div id="region" role="application" aria-label={tx('OUTLINE_TEXT_AREAS')} style={{ position: 'absolute', inset: 0, cursor: 'crosshair', touchAction: 'none' }}
        onPointerDown={e => { e.currentTarget.setPointerCapture(e.pointerId); setDrag(point(e)); }} onPointerMove={move} onPointerUp={() => setDrag(null)}>
        {box && <div style={{ position: 'absolute', left: box[0], top: box[1], width: box[2], height: box[3], border: '2px solid var(--accent)', background: '#4f8cff33' }} />}
      </div>
    </div>
    {url && <input type="range" min="0" max="1" step="0.001" defaultValue="0.25" aria-label={tx('CHOOSE_A_FRAME_TO_VIEW')} style={{ width: '100%', maxWidth: 560 }}
      onChange={e => { if (video.current) video.current.currentTime = e.target.value * video.current.duration; }} />}
    <div className="checks"><button type="button" className="pick" id="region-bottom" onClick={() => onChange('0,0.667,1,0.333')}>{tx('LOWER_THIRD_SUBTITLES')}</button>
      <button type="button" className="pick" onClick={() => onChange('')}>{tx('WHOLE_FRAME')}</button></div>
  </div>;
}

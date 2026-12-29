/* The preview with the areas on it; dragging marks a new one. Areas are fractions, so they survive any size. */
import { useRef, useState } from 'react';

const pct = n => n * 100 + '%';
const box = r => ({ left: pct(r.x), top: pct(r.y), width: pct(r.w), height: pct(r.h) });

export default function RegionPicker({ regions, onAdd, children }) {
  const from = useRef(null);
  const [drawing, setDrawing] = useState(null);
  const at = e => {
    const r = e.currentTarget.getBoundingClientRect();
    return { x: Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), y: Math.min(1, Math.max(0, (e.clientY - r.top) / r.height)) };
  };
  const move = e => {
    if (!from.current) return;
    const a = from.current, b = at(e);
    setDrawing({ x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) });
  };
  const up = () => {
    from.current = null;
    if (drawing && drawing.w > 0.02 && drawing.h > 0.02) onAdd(drawing);
    setDrawing(null);
  };
  return <div className="screen-pick" onPointerDown={e => { e.currentTarget.setPointerCapture(e.pointerId); from.current = at(e); }} onPointerMove={move} onPointerUp={up}
    onPointerCancel={() => { from.current = null; setDrawing(null); }}>
    {children}
    {regions.map((r, i) => r.on && <div key={r.id} className="screen-area" style={box(r)}><b>{i + 1}</b></div>)}
    {drawing && <div className="screen-area" style={box(drawing)} />}
  </div>;
}

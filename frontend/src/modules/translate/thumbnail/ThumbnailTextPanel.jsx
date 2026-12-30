/* Thumbnail text overlay controls: presets, block tabs, font/color/outline/band sliders. */
import { tx } from '../../../i18n/core.js';
import { Button, Card, Field, Select, Area, Check, colorStyle } from '../../../components/ui.jsx';
import { moveBlock } from '../../../lib/thumbnail.js';

export const thumbSlider = (id, label, value, min, max, step, onChange, shown) =>
  <div><label className="f" htmlFor={id}>{label}{shown !== undefined && <b> {shown}</b>}</label>
    <input type="range" id={id} min={min} max={max} step={step} value={value} onChange={e => onChange(Number(e.target.value))} style={{ width: '100%' }} /></div>;

export default function ThumbnailTextPanel({ blocks, sel, setSel, w, h, onPreset, onAdd, onRemove, onPatch }) {
  const b = blocks[sel] || blocks[0];
  return <Card title={tx('TEXT_ON_IMAGE')}>
    <div className="seg" role="group" aria-label={tx('THUMB_PRESETS')}>
      {[['bottom', tx('THUMB_PRESET_BOTTOM')], ['topBottom', tx('THUMB_PRESET_TOP_BOTTOM')], ['middle', tx('THUMB_PRESET_MIDDLE')]].map(([k, t]) =>
        <button type="button" key={k} id={'th-preset-' + k} onClick={() => onPreset(k)}>{t}</button>)}
    </div>
    <div className="actions" style={{ justifyContent: 'flex-start', marginBottom: 12 }}>
      {blocks.map((_, i) => <Button key={i} variant={i === sel ? 'accent' : 'secondary'} aria-pressed={i === sel} id={'th-block-' + i} onClick={() => setSel(i)}>{tx('THUMB_TEXT_N', i + 1)}</Button>)}
      {blocks.length < 3 && <Button id="th-add" onClick={onAdd}>{tx('THUMB_ADD_TEXT')}</Button>}
      {blocks.length > 1 && <Button variant="danger" id="th-remove" onClick={onRemove}>{tx('THUMB_REMOVE_TEXT')}</Button>}
    </div>
    {b && <>
      <Field label={tx('THUMB_CONTENT')}><Area id="th-text" rows={2} maxLength={200} value={b.text} onChange={text => onPatch({ text })} /></Field>
      <div className="grid" style={{ marginTop: 10 }}>
        {thumbSlider('th-size', tx('THUMB_FONT_SIZE'), b.size, 0.04, 0.3, 0.005, size => onPatch({ size }), Math.round(b.size * 100) + '%')}
        <Field label={tx('THUMB_COLOR')}><input type="color" id="th-color" value={b.color} onChange={e => onPatch({ color: e.target.value })} style={colorStyle} /></Field>
        {thumbSlider('th-outline', tx('THUMB_OUTLINE'), b.outline, 0, 0.3, 0.01, outline => onPatch({ outline }), Math.round(b.outline * 100) + '%')}
        <Field label={tx('THUMB_OUTLINE_COLOR')}><input type="color" id="th-outline-color" value={b.outlineColor} onChange={e => onPatch({ outlineColor: e.target.value })} style={colorStyle} /></Field>
        <Field label={tx('THUMB_ALIGN')}><Select id="th-align" value={b.align} onChange={align => onPatch({ align })}
          options={[['left', tx('THUMB_LEFT')], ['center', tx('THUMB_CENTER')], ['right', tx('THUMB_RIGHT')]]} /></Field>
        {thumbSlider('th-x', tx('THUMB_POS_X'), b.x, 0, 1, 0.005, x => onPatch(moveBlock(b, x, b.y, w, h)), Math.round(b.x * 100) + '%')}
        {thumbSlider('th-y', tx('THUMB_POS_Y'), b.y, 0, 1, 0.005, y => onPatch(moveBlock(b, b.x, y, w, h)), Math.round(b.y * 100) + '%')}
      </div>
      <Check checked={b.band} onChange={band => onPatch({ band })} id="th-band">{tx('THUMB_BAND')}</Check>
      {b.band && <div className="grid">
        <Field label={tx('THUMB_BAND_COLOR')}><input type="color" id="th-band-color" value={b.bandColor} onChange={e => onPatch({ bandColor: e.target.value })} style={colorStyle} /></Field>
        {thumbSlider('th-band-opacity', tx('THUMB_BAND_OPACITY'), b.bandOpacity, 0.1, 1, 0.05, bandOpacity => onPatch({ bandOpacity }), Math.round(b.bandOpacity * 100) + '%')}
      </div>}
    </>}
  </Card>;
}

/* Watermark: one image kept by the app, laid over a corner of the video. */
import { tx } from '../../../i18n/core.js';
import { useEffect, useState } from 'react';
import { api } from '../../../lib/api.js';
import { Field, Select } from '../../../components/ui.jsx';

export const LOGO_SPOTS = () => [['', tx('DO_NOT_INSERT')], ['tl', tx('TOP_LEFT_CORNER')], ['tr', tx('TOP_RIGHT_CORNER')], ['bl', tx('BOTTOM_LEFT_CORNER')], ['br', tx('BOTTOM_RIGHT_CORNER')]];

export default function LogoPicker({ v, set }) {
  const [version, setVersion] = useState(0);
  const [has, setHas] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => { fetch('/api/logo').then(r => setHas(r.status === 200)).catch(() => {}); }, [version]);
  const upload = async file => {
    if (!file) return;
    const body = new FormData();
    body.set('file', file);
    try { await api('/api/logo', { body }); setError(''); setVersion(version + 1); } catch (e) { setError(e.message); }
  };
  return <div style={{ marginTop: 14 }}>
    <div className="grid">
      <Field label={tx('LOGO_WATERMARK')}><Select id="v-logo" value={v.logo_pos} onChange={set('logo_pos')}
        options={LOGO_SPOTS()} /></Field>
      {v.logo_pos && <div><label className="f">{tx('CLARITY', <b>{v.logo_opacity}%</b>)}</label>
        <input type="range" min="10" max="100" value={v.logo_opacity} onChange={e => set('logo_opacity')(e.target.value)} style={{ width: '100%' }} /></div>}
    </div>
    {v.logo_pos && <div style={{ marginTop: 10 }}>
      <label className="f">{tx('LOGO_IMAGE_TRANSPARENT_PNG_LOOKS_BEST', has ? ' ' + tx('ALREADY_SET_CHOOSE_ANOTHER_IMAGE_REPLACE') : ' ' + tx('NONE_YET_3'))}</label>
      <input type="file" id="logo-file" accept="image/png,image/jpeg" onChange={e => upload(e.target.files[0])} />
      {has && <img src={'/api/logo?v=' + version} alt={tx('CURRENT_LOGO')} style={{ maxHeight: 48, marginTop: 8 }} />}
      {error && <p className="hint" style={{ color: 'var(--err)' }}>{error}</p>}
    </div>}
  </div>;
}

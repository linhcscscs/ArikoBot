import { tx } from '../../../i18n/core.js';
import { useEffect, useState } from 'react';
import { api } from '../../../lib/api.js';
import { Card } from '../../../components/ui.jsx';
import { openUpdate } from './UpdateCard.jsx';

export default function NativeCard({ active }) {
  const [found, setFound] = useState(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  useEffect(() => { if (active) api('/api/native').then(x => setFound(x.found)).catch(() => {}); }, [active]);
  const run = async action => {
    setBusy(true); setError('');
    try { await action(); } catch (e) { setError(e.message); }
    setBusy(false);
  };
  const open = async () => {
    const desktop = !!window.vtDesktop;
    await api('/api/native', { body: { calm: matchMedia('(prefers-reduced-motion: reduce)').matches, desktop } });
    // the desktop window keeps the server alive, so it hides until the Rust window closes
    if (desktop) window.vtDesktop.hideForNative(); else window.dispatchEvent(new Event('vt-moved'));
  };
  if (found === null) return null; // a remote client, or a server without it
  return <Card title={tx('RUST_INTERFACE_EXPERIMENTAL')} id="native">
    <p className="hint">{tx('RUST_INTERFACE_ABOUT')}</p>
    {found
      ? <button type="button" className="go" disabled={busy} onClick={() => run(open)}>{tx('OPEN_RUST_INTERFACE')}</button>
      // the update table lists the optional parts that are not installed, each with its own download
      : <button type="button" className="pick" disabled={busy} onClick={() => run(async () => openUpdate(await api('/api/update', { body: { do: 'check' } })))}>{tx('GET_RUST_INTERFACE')}</button>}
    {error && <div className="res warn" role="alert">{error}</div>}
  </Card>;
}

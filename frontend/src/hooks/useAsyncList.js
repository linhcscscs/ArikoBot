/* Fetch a list once the pane is active/ready (only for the first time), expose { items, loading, error, reload } and re-fetch on a custom window event. */
import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../lib/api.js';

export function useAsyncList(url, opts = {}) {
  const { active = true, ready = true, eventName } = opts;
  const [items, setItems] = useState(null); // null = never loaded successfully
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const alive = useRef(true), done = useRef(''), seq = useRef(0);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []); // remount (StrictMode) must re-arm the guard

  const load = useCallback(async () => {
    const mine = ++seq.current;
    const fresh = () => alive.current && mine === seq.current; // an older answer must not overwrite a newer one
    setError(''); setLoading(true);
    try {
      const data = await api(url);
      if (!fresh()) return;
      setItems(data); done.current = url; // success only: a failed load retries on the next activation
    } catch (e) { if (fresh()) setError(e.message); }
    finally { if (fresh()) setLoading(false); }
  }, [url]);

  useEffect(() => { if (active && ready && done.current !== url) load(); }, [active, ready, url, load]);
  useEffect(() => {
    if (!eventName) return;
    const onEvent = () => { if (active && ready) load(); else done.current = ''; }; // pane hidden: mark stale so the next activation refetches
    window.addEventListener(eventName, onEvent);
    return () => window.removeEventListener(eventName, onEvent);
  }, [eventName, active, ready, load]);

  return { items, loading, error, reload: load };
}

export default useAsyncList;

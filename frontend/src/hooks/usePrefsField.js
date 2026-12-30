/* Safe localStorage + /api/prefs hook for a single preference key (wrapped in try/catch). */
import { useEffect, useRef, useState } from 'react';
import { store } from '../lib/prefs.js';

function readField(key, fallback, parse) {
  const def = () => (typeof fallback === 'function' ? fallback() : fallback);
  try {
    const raw = localStorage.getItem(key);
    if (raw === null) return def();
    if (parse) return parse(raw);
    return JSON.parse(raw);
  } catch {
    return def();
  }
}

export function usePrefsField(key, fallback, opts = {}) {
  const { parse, serialize, sync = false } = opts;
  const optsRef = useRef({ parse, serialize, fallback });
  optsRef.current = { parse, serialize, fallback };

  const [value, setValue] = useState(() => readField(key, fallback, parse));
  const first = useRef(true);

  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    try {
      const ser = optsRef.current.serialize;
      const text = ser ? ser(value) : (typeof value === 'string' ? value : JSON.stringify(value));
      store(key, text);
    } catch {
      /* blocked or unserializable storage must not break the page */
    }
  }, [key, value]);

  useEffect(() => {
    if (!sync) return;
    const onStorage = e => {
      if (e.key !== key || e.newValue === null) return;
      setValue(readField(key, optsRef.current.fallback, optsRef.current.parse));
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, [key, sync]);

  return [value, setValue];
}

export const usePrefs = usePrefsField;

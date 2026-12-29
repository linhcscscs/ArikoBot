/* F3 compose (2.1): what the page and the workflow block share — the template list fetched once per session from
   GET /api/compose/templates, the labels it renders, and the checks the JSON data box runs. Spec: docs/design/agy-2.1-s6-compose-ui.md. */
import { useEffect, useState } from 'react';
import { tx } from '../i18n/core.js';
import { api } from './api.js';

let meta = null, pending = null;
const refresh = () => pending || (pending = api('/api/compose/templates').then(m => { meta = m; pending = null; return m }, e => { pending = null; throw e }));

/* [state, retry] — state.meta is {templates, sizes, fps, maxSeconds} or null while loading, state.error says why it failed;
   every caller shares one fetch per session (an unmounted block re-reads the cache, never the network) */
export function useComposeMeta(active = true) {
  const [state, setState] = useState({ meta, error: '' });
  const retry = () => refresh().then(m => setState({ meta: m, error: '' }), e => setState(old => ({ ...old, error: e.message })));
  useEffect(() => { if (active && !meta) retry(); }, [active]); // eslint-disable-line react-hooks/exhaustive-deps — retry shares one fetch through pending, but every caller keeps its own answer
  return [state, retry];
}

/* the three shipped templates get proper names, a newer file shows its own id */
const TPL = { intro: 'COMPOSE_TPL_INTRO', 'lower-third': 'COMPOSE_TPL_LOWER_THIRD', product: 'COMPOSE_TPL_PRODUCT' };
export const templateLabel = id => (TPL[id] ? tx(TPL[id]) : id);
const SIZE = { '1280x720': '1280×720 (16:9)', '1920x1080': '1920×1080 (16:9)', '1080x1920': '1080×1920 (9:16)' };
export const sizeLabel = s => SIZE[s] || s;

/* the data box holds one plain JSON object; "" means "override nothing" */
export const parseJsonObject = text => {
  const t = String(text || '').trim();
  if (!t) return { ok: true, value: {} };
  try {
    const v = JSON.parse(t);
    if (v && typeof v === 'object' && !Array.isArray(v)) return { ok: true, value: v };
  } catch { /* reported as invalid */ }
  return { ok: false, error: tx('COMPOSE_DATA_INVALID') };
};

export const formatBytes = n => n >= 1e6 ? (n / 1048576).toFixed(1) + ' MB' : Math.max(1, Math.round(n / 1024)) + ' KB';

import { fromServer, tx } from '../i18n/core.js';

function decodeArgs(header) {
  if (!header) return null;
  try {
    const bytes = Uint8Array.from(atob(header), c => c.charCodeAt(0));
    const parsed = JSON.parse(new TextDecoder().decode(bytes));
    return Array.isArray(parsed) ? parsed : null;
  } catch { return null; }
}

/* turns a failed HTTP response into an Error, preferring the server's language code over its Vietnamese sentence */
export function responseError(r, text) {
  let code = r.headers?.get?.('x-i18n-code') || '';
  let args = decodeArgs(r.headers?.get?.('x-i18n-args'));
  let fallback = text || '';
  if (!code && fallback.trimStart().startsWith('{')) {
    try {
      const data = JSON.parse(fallback);
      if (data && typeof data === 'object') {
        if (typeof data.code === 'string') { code = data.code; args = Array.isArray(data.args) ? data.args : null; }
        if (typeof data.error === 'string') fallback = data.error;
      }
    } catch { /* plain text */ }
  }
  const err = new Error(fromServer(code, args, fallback) || String(r.status));
  err.status = r.status;
  if (code) err.code = code;
  return err;
}

/* fetch that throws the server's message and returns JSON (or null). Objects are sent as JSON, FormData as is. */
export async function api(url, { body, method } = {}) {
  const json = body !== undefined && !(body instanceof FormData);
  const r = await fetch(url, {
    method: method || (body !== undefined ? 'POST' : 'GET'),
    headers: json ? { 'content-type': 'application/json' } : undefined,
    body: json ? JSON.stringify(body) : body,
  });
  const text = await r.text();
  if (!r.ok) throw responseError(r, text);
  try { return text ? JSON.parse(text) : null; } catch { throw new Error(tx('SERVER_ANSWER_NOT_UNDERSTOOD')); } // e.g. a proxy's HTML page
}

export const toForm = obj => {
  const fd = new FormData();
  for (const [k, v] of Object.entries(obj)) if (v !== undefined && v !== null) fd.set(k, v);
  return fd;
};

export const sleep = ms => new Promise(r => setTimeout(r, ms));

export const download = (name, text) => {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
  a.download = name;
  a.click();
  URL.revokeObjectURL(a.href);
};

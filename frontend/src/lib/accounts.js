/* Named AI accounts (vt-accounts): [{id, name, refine, rurl, rmodel}], no keys. The one in use is settings.racct, and the
   settings keep its provider, address and model as refine / rurl / rmodel, the names every page already reads. An account's
   key is in the slot "acct:<id>"; the server lends it to the "provider|url" slot while the account is in use. */

export const parseAccounts = text => { try { const a = JSON.parse(text); return Array.isArray(a) ? a.filter(x => x && x.id) : []; } catch { return []; } };

/* settings from before accounts (no racct yet) take the one account made from them by the server (Prefs.cs FirstAccount) */
export function adopt(settings, list) {
  if (settings.racct !== undefined || !settings.refine) return settings;
  const same = list.filter(a => a.refine === settings.refine && (a.rurl || '') === (settings.rurl || '') && (a.rmodel || '') === (settings.rmodel || ''));
  return same.length === 1 ? { ...settings, racct: same[0].id } : settings;
}

/* the settings with this account in use; none: no AI */
export const applyAccount = (settings, a) => ({ ...settings, racct: a?.id || '', refine: a?.refine || '', rurl: a?.rurl || '', rmodel: a?.rmodel || '' });

/* where the key box of the settings reads and writes */
export const keySlot = settings => settings.racct ? `acct:${settings.racct}` : `${settings.refine}|${settings.rurl}`;

export const newId = () => (globalThis.crypto?.randomUUID?.() || String(Math.random()).slice(2) + Date.now().toString(16)).replace(/-/g, '').slice(0, 8);

/* list and settings after an edit of one account: the one in use carries its change into the settings */
export function editAccount(list, settings, id, patch) {
  const next = list.map(a => a.id === id ? { ...a, ...patch } : a);
  return { list: next, settings: settings.racct === id ? applyAccount(settings, next.find(a => a.id === id)) : settings };
}

/* the settings fields changed from was to now (never the key); the AI in use goes as a whole, so an account is never saved with
   another one's provider or address. null: nothing changed */
const AI = ['racct', 'refine', 'rurl', 'rmodel'];
export function changedSettings(was, now) {
  const out = {};
  for (const k of Object.keys(now)) if (k !== 'rkey' && now[k] !== was[k]) out[k] = now[k];
  if (AI.some(k => k in out)) for (const k of AI) out[k] = now[k];
  return Object.keys(out).length ? out : null;
}

/* deleting the account in use leaves no AI in use */
export function removeAccount(list, settings, id) {
  return { list: list.filter(a => a.id !== id), settings: settings.racct === id ? applyAccount(settings, null) : settings };
}

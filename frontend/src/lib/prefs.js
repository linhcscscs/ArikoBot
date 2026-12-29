/* The user's choices: in localStorage for the pages, mirrored to the app's data folder (/api/prefs) so they survive a
   restart and are shared by the desktop window and the browser. The plain Python server has no such address: browser only. */
import { api, sleep } from './api.js';
import { fromServer, tx } from '../i18n/core.js';

const NAMES = ['vt-settings', 'vt-style', 'vt-skills', 'vt-hidden', 'vt-presets', 'vt-video', 'vt-workflow', 'vt-lang', 'vt-lang-installed', 'vt-screen', 'vt-theme', 'vt-live', 'vt-changer', 'vt-accounts'];
/* "provider|url" -> key; never put into localStorage. The app sends a mask for a saved key, never the key: requests carry the
   mask back and the app fills the real key in; saving the mask keeps the key, saving '' removes it. */
export let apiKeys = {};
let waiting = { values: {}, keys: {} }, sending = false, online = false, failed = null; // failed: why the last PUT did not arrive

/* a blocked or full storage (private mode, quota) must never break the page: reads give null, writes are dropped */
const readLS = name => { try { return localStorage.getItem(name); } catch { return null; } };
/* changed here but not yet confirmed by the app: a page closed in between must not get the older copy back */
const unsent = () => { try { return new Set(JSON.parse(localStorage.getItem('vt-unsent'))); } catch { return new Set(); } };
/* with each such name, the app's copy the change was made from ("vt-based"). A change sent later (after a reload, or again
   after a failed save) goes out only while the app still holds that copy, or none; when the app holds another copy by then
   (saved by another window since), that copy is kept, never overwritten, and the user is told the change made here was dropped */
const bases = () => { try { return JSON.parse(localStorage.getItem('vt-based')) || {}; } catch { return {}; } };
const based = from => { try { localStorage.setItem('vt-based', JSON.stringify(from)); } catch { /* blocked or full */ } };
const mark = names => {
  const left = new Set(names);
  try { localStorage.setItem('vt-unsent', JSON.stringify([...left])); } catch { /* blocked or full */ }
  based(Object.fromEntries(Object.entries(bases()).filter(([n]) => left.has(n))));
};
/* said once the page has its language (loadPrefs runs before it is chosen) */
function tell(code, n = 0) { const text = tx(code); if (text === code && n < 50) setTimeout(tell, 200, code, n + 1); else alert(text); }
/* a key deletion is kept there as "key:<slot>" (the slot only, never a key), so a closed page still sends it */
const DEL = 'key:';
const has = (b, n) => n.startsWith(DEL) ? n.slice(DEL.length) in b.keys : n in b.values;

/* before what failed to arrive is sent again: the app may hold another copy by now (saved by another window meanwhile). The
   same rule as after a reload: such a name is not sent, the app's copy is taken and the user is told */
async function check(body) {
  const now = await api('/api/prefs'), from = bases(), mine = unsent();
  let lost = false;
  for (const [name, mineNow] of Object.entries(body.values)) {
    const there = now.values[name];
    if (there === undefined || there !== mineNow && from[name] === there) continue;
    delete body.values[name];
    if (there === mineNow) { // it had arrived, only its answer was lost
      if (name in waiting.values) from[name] = there; else mine.delete(name);
      continue;
    }
    lost = true; mine.delete(name); delete waiting.values[name];
    const old = readLS(name);
    try { localStorage.setItem(name, there); } catch { continue; }
    if (typeof window !== 'undefined') window.dispatchEvent(new StorageEvent('storage', { key: name, oldValue: old, newValue: there }));
  }
  based(from);
  mark(mine);
  if (lost) tell('RECORD_CHANGED_ELSEWHERE');
}

/* one request at a time, so an older value can never arrive after a newer one. A PUT that fails (no answer, or a 500 such as
   FILE_DAMAGED_NOT_SAVED_OLD_KEPT_AS_BAD: "try again") is sent again by itself after 1, 4 and 15 s, the user told once when the
   second try fails too; after that it waits for the next thing the user saves: never lost in silence, never asked for ever */
const WAITS = [1000, 4000, 15000];
let tries = 0, timer = null, stopped = false;
async function send() {
  if (sending || !online || timer || stopped) return;
  sending = true;
  while (Object.keys(waiting.values).length || Object.keys(waiting.keys).length) {
    const body = waiting;
    waiting = { values: {}, keys: {} };
    try {
      if (failed) await check(body);
      if (Object.keys(body.values).length || Object.keys(body.keys).length) try { await api('/api/prefs', { method: 'PUT', body }); }
      catch (e) { if (!(e.status >= 400 && e.status < 500)) throw e; alert(e.message); } // e.g. AT_MOST_KEYS: the rest was saved, sending again changes nothing
      // changed again meanwhile: that change is now made from the copy that just arrived
      const from = bases(); for (const n in body.values) if (n in waiting.values) from[n] = body.values[n];
      based(from);
      mark([...unsent()].filter(n => !has(body, n) || has(waiting, n)));
      failed = null; tries = 0;
    } catch (e) {
      failed = e;
      if (tries === 1) alert(e.status ? e.message : tx('COULD_NOT_SAVE', e.message)); // the app's own sentence when it answered
      if (tries < WAITS.length) timer = setTimeout(() => { timer = null; send(); }, WAITS[tries++]);
      else { tries = 0; stopped = true; }
      // kept for the next save; what was chosen meanwhile is newer and wins
      waiting = { values: { ...body.values, ...waiting.values }, keys: { ...body.keys, ...waiting.keys } };
      break;
    }
  }
  sending = false;
}
/* something new to save: also what gave up waiting is tried again */
const push = () => { stopped = false; send(); };

function put(name, value, base) {
  // a full store must not stop the value from reaching the app
  try {
    const old = localStorage.getItem(name), from = bases(), mine = unsent();
    localStorage.setItem(name, value);
    // made from the copy just read (storeEdit), else from the one before the first change still unsent
    if (base !== undefined || !mine.has(name)) from[name] = base !== undefined ? base : old;
    based(from);
    mark(mine.add(name));
  } catch { /* quota */ }
  waiting.values[name] = value;
  push();
}

export function store(name, value) {
  if (readLS(name) !== value) put(name, value);
}

/* An edit of a value another tab or the desktop window may have saved since this page read it (accounts, settings, hidden
   features): the app's copy is read right before the write and only this edit is applied to it, so an older copy held by this
   page never undoes what was saved elsewhere (for accounts: the server drops the key of every account missing from the list).
   edit: saved text (or null) -> new text. Edits run one at a time, in order. Resolves with the text now saved; rejects, writing
   nothing and telling the user, when the app's copy cannot be read (callers then show the stored value again). Without a prefs
   server (plain Python server, offline start) the edit applies to this browser's copy. */
let edits = Promise.resolve(), toldAt = 0;
const held = new Map(); // key slots changed here, waiting behind the edits before them -> how many times
const refuse = e => { if (Date.now() - toldAt > 5000) { toldAt = Date.now(); alert(tx('COULD_NOT_SAVE', e?.message || '')); } throw e || new Error(''); }; // once for a row of them (a field typed into)
export function storeEdit(name, edit) {
  const run = async () => {
    let saved = readLS(name), base;
    if (online) {
      // this page's older copy is never written in place of the app's: a read that failed (the app busy) is asked again, then refused
      if (!await sent()) refuse(failed);
      let now;
      for (let i = 0; ; i++) try { now = await api('/api/prefs'); break; } catch (e) { if (i >= 3) refuse(e); await sleep(300); }
      base = null;
      if (name in now.values) base = saved = now.values[name];
      // marks of keys saved elsewhere (an account added in another tab), so their boxes show a key is kept; a key typed here wins
      for (const [slot, mask] of Object.entries(now.keys || {})) if (!(slot in apiKeys) && !(slot in waiting.keys) && !held.has(slot)) apiKeys[slot] = mask;
    }
    const next = edit(saved);
    if (next !== saved) put(name, next, base); // sent even when this browser already holds it: the app's copy is what differs
    else try { localStorage.setItem(name, next); } catch { /* quota */ }
    return next;
  };
  return edits = edits.then(run, run);
}

/* waits for what was just stored to reach the app, so the server reads the same thing as the page; false: it did not arrive */
async function sent() {
  const left = () => online && (sending || Object.keys(waiting.values).length > 0);
  for (let i = 0; i < 100 && left() && !timer && !stopped; i++) { send(); await new Promise(r => setTimeout(r, 50)); } // not while a failed save waits for its next try
  return !left();
}
export async function flush() { await edits.catch(() => {}); return sent(); }

/* after what was stored reached the app, its accounts (the app may have added one, Prefs.cs Merge) and key marks; null: not now */
export async function refetchAccounts() {
  if (!await flush()) return null;
  try { const saved = await api('/api/prefs'); apiKeys = saved.keys || {}; return saved.values['vt-accounts'] ?? null; } catch { return null; }
}

export function storeKey(slot, key) {
  if (key) apiKeys[slot] = key; else delete apiKeys[slot];
  try { const u = unsent(); if (key) u.delete(DEL + slot); else u.add(DEL + slot); mark(u); } catch { /* quota */ }
  // after the edits stored before it: the key of an account just added must not reach the app before the account does (Prefs.cs
  // Merge drops a key whose account it has not seen in the list before)
  held.set(slot, (held.get(slot) || 0) + 1);
  const go = () => { waiting.keys[slot] = key; if (held.get(slot) > 1) held.set(slot, held.get(slot) - 1); else held.delete(slot); push(); };
  edits = edits.then(go, go);
}

/* the app found its settings file damaged, kept it as prefs.json.bad and took back what could still be read (Prefs.cs Recover):
   said once, then the app is told it was shown, so no other window says it again */
function told(saved) {
  if (!saved.notice) return;
  alert(fromServer(saved.notice.code, saved.notice.args, saved.notice.text));
  api('/api/prefs/notice', { method: 'DELETE' }).catch(() => {});
}

/* a window shown again (the desktop window and a browser keep their own storage) takes what the app has now for every name it
   has nothing unsent of; pages that follow another tab ("storage" event) follow this the same way */
async function shown() {
  if (document.hidden || !online) return;
  let now; try { now = await api('/api/prefs'); } catch { return; }
  const mine = unsent();
  for (const name of NAMES) {
    const v = now.values[name], old = readLS(name);
    if (typeof v !== 'string' || v === old || mine.has(name) || name in waiting.values) continue;
    try { localStorage.setItem(name, v); } catch { continue; }
    window.dispatchEvent(new StorageEvent('storage', { key: name, oldValue: old, newValue: v }));
  }
  told(now);
}
if (typeof document !== 'undefined') document.addEventListener('visibilitychange', shown);

/* before the first render: what the app has saved wins; what only this browser has is handed over; a change not confirmed
   goes out only on the copy it was made from (see bases) */
export async function loadPrefs() {
  let saved;
  try { saved = await api('/api/prefs'); } catch { return; }
  online = true;
  apiKeys = saved.keys || {};
  const mine = unsent(), from = bases();
  let lost = false;
  for (const name of NAMES) {
    const here = readLS(name), there = saved.values[name];
    if (mine.has(name)) {
      // unsent, and the app still has the copy it was made from (or none): sent now
      if (here !== null && here !== there && (there === undefined || from[name] === there)) { waiting.values[name] = here; continue; }
      // it arrived after all, or the app has another copy by now (saved elsewhere since): that one is kept
      mine.delete(name);
      if (here !== null && here !== there) lost = true;
    }
    if (there !== undefined) { try { localStorage.setItem(name, there); } catch { /* blocked or full: the app's copy still shows */ } }
    else if (here !== null) waiting.values[name] = here;
  }
  try { mark(mine); } catch { /* quota */ }
  if (lost) tell('RECORD_CHANGED_ELSEWHERE');
  for (const n of mine) if (n.startsWith(DEL)) { const slot = n.slice(DEL.length); waiting.keys[slot] = ''; delete apiKeys[slot]; }
  send();
  told(saved); // after vt-lang is in place
}

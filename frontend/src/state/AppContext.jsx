/* App-wide state: settings, navigation, setup state, installed voices, skill packs and the draft of the next post. */
import { tx, fromServer } from '../i18n/core.js';
import { createContext, use, useCallback, useEffect, useRef, useState } from 'react';
import { api, sleep } from '../lib/api.js';
import { apiKeys, refetchAccounts, store, storeEdit, storeKey } from '../lib/prefs.js';
import { adopt, applyAccount, changedSettings, editAccount, keySlot, newId, parseAccounts, removeAccount } from '../lib/accounts.js';
import { cleanSkills, loadSkills } from '../lib/skills.js';
import { loadHidden } from '../lib/features.js';
import { migrateStyle } from '../lib/videoJob.js';

const Ctx = createContext(null);
export const useApp = () => use(Ctx);
/* the shell's one poll of /api/jobs (shell/JobPill.jsx useJobs), for pages that list jobs */
export const JobsCtx = createContext(null);

const saved = () => { try { return JSON.parse(localStorage.getItem('vt-settings')) || {}; } catch { return {}; } };
/* a blocked or full storage (private mode, quota) must never break the page: reads give null, writes are dropped */
const readLS = name => { try { return localStorage.getItem(name); } catch { return null; } };

function useSettings() {
  /* named AI accounts: switching is one click, the key stays on the server */
  const [accounts, setAccountList] = useState(() => parseAccounts(readLS('vt-accounts')));
  const [chosen, setS] = useState(() => ({ accents: true, refine: '', rmodel: '', rurl: '', racct: '', exp: '', name: '', imp: '', gloss: '', ...adopt(saved(), accounts) }));
  const [keys, setKeys] = useState(() => ({ ...apiKeys }));
  // the key belongs to the account, or to the provider and address it was typed for: switching never sends it somewhere else
  const slot = keySlot(chosen);
  const s = { ...chosen, rkey: (chosen.refine && keys[slot]) || '' };
  /* only what this page changed is written, onto the copy saved now (storeEdit): a tab or window left open on older settings
     never puts back a value changed elsewhere. The key is kept apart, encrypted. */
  const known = useRef(null), pending = useRef({ settings: 0, accounts: 0 });
  if (known.current === null) known.current = saved(); // the first write adds the defaults (and the adopted account) only
  const writeSettings = now => {
    const diff = changedSettings(known.current, now);
    known.current = now;
    if (!diff) return Promise.resolve();
    pending.current.settings++;
    return storeEdit('vt-settings', text => { let v; try { v = JSON.parse(text); } catch { /* none yet */ } return JSON.stringify({ ...(v && typeof v === 'object' ? v : {}), ...diff }); })
      .catch(() => readLS('vt-settings')) // refused (prefs.js told the user): the stored settings again
      .then(text => { // the page shows what the app now has, once no edit of its own is on the way
        if (--pending.current.settings) return;
        let v; try { v = JSON.parse(text); } catch { return; }
        const base = known.current, next = { ...base, ...v };
        setS(old => { if (old !== base) return old; known.current = next; return next; }); // an edit made since: it is on its way
        setKeys({ ...apiKeys });
      });
  };
  useEffect(() => { writeSettings(chosen); }, [chosen]); // eslint-disable-line react-hooks/exhaustive-deps
  // the box shows the server's mask for a saved key: typing into it replaces the key, it never joins the stars to it
  const putKey = (at, v) => { storeKey(at, apiKeys[at] === '********' && v !== '********' ? v.replace(/^\*+|\*+$/g, '') : v); setKeys({ ...apiKeys }); };
  const set = useCallback((k, v) => {
    if (k === 'rkey') return putKey(slot, v);
    // another provider or address is no longer the account in use: its key must not follow
    setS(old => ({ ...old, [k]: v, ...(k === 'refine' || k === 'rurl' ? { racct: '' } : {}) }));
  }, [slot]);

  // shown at once; saved as an edit of the list the app has now (an older list would lose the accounts and keys added elsewhere)
  const saveList = (list, edit) => {
    setAccountList(list);
    pending.current.accounts++;
    storeEdit('vt-accounts', text => JSON.stringify(edit(parseAccounts(text)))).catch(() => readLS('vt-accounts')).then(text => {
      if (!--pending.current.accounts) { setAccountList(parseAccounts(text)); setKeys({ ...apiKeys }); }
    });
  };
  const pickAccount = id => {
    const next = applyAccount(chosen, accounts.find(a => a.id === id));
    setS(next);
    // a key typed with no account in use goes to the account picked or to a new one (Prefs.cs Merge), from any account before
    // (the typed key may sit at the picked account's provider and address): show what the app did
    writeSettings(next).then(refetchAccounts).then(v => { if (v == null) return; try { localStorage.setItem('vt-accounts', v); } catch { /* blocked or full: the app's list is shown regardless */ } setAccountList(parseAccounts(v)); setKeys({ ...apiKeys }); });
  };
  const addAccount = fields => {
    const a = { id: newId(), name: '', refine: '', rurl: '', rmodel: '', ...fields };
    saveList([...accounts, a], list => list.some(x => x.id === a.id) ? list : [...list, a]);
    return a.id;
  };
  const changeAccount = (id, patch) => {
    const old = accounts.find(a => a.id === id), r = editAccount(accounts, chosen, id, patch);
    // an account deleted elsewhere meanwhile stays deleted
    saveList(r.list, list => list.map(a => a.id === id ? { ...a, ...patch } : a)); setS(r.settings);
    // a key typed for one server is never sent to another: a new provider or address needs the key typed again
    if (old && keys[`acct:${id}`] && ['refine', 'rurl'].some(k => k in patch && patch[k] !== old[k])) putKey(`acct:${id}`, '');
  };
  const deleteAccount = id => { const r = removeAccount(accounts, chosen, id); saveList(r.list, list => list.filter(a => a.id !== id)); setS(r.settings); putKey(`acct:${id}`, ''); };
  const accountKey = id => keys[`acct:${id}`] || '';
  const setAccountKey = (id, v) => putKey(`acct:${id}`, v);
  /* fields every job request carries */
  const common = () => ({ accents: s.accents, refine: s.refine || '', refine_model: s.rmodel, refine_url: s.rurl, refine_key: s.rkey,
    export_dir: s.exp, export_name: s.name, glossary: s.gloss });
  return { s, set, common, accounts, pickAccount, addAccount, changeAccount, deleteAccount, accountKey, setAccountKey };
}

export function AppProvider({ children, nav }) {
  const settings = useSettings();
  const [setup, setSetup] = useState({ ready: false, message: '' });
  const [voices, setVoices] = useState({ piper: [], profiles: [] });
  const [skills, setSkillState] = useState(loadSkills);
  // one shape for every saved style: a 2.0.1 six-field style (pos) is migrated on load, pos never comes back
  const [style, setStyle] = useState(() => {
    try { return migrateStyle(JSON.parse(localStorage.getItem('vt-style'))); } catch { return migrateStyle(null); }
  });
  useEffect(() => { store('vt-style', JSON.stringify(style)); }, [style]);
  const [videoPatch, setVideoPatch] = useState(null); // settings another tab wants applied to the video tab
  const [config, setConfig] = useState({}); // folders, from the server
  useEffect(() => { api('/api/config').then(setConfig).catch(() => {}); }, []);
  const [hidden, setHiddenState] = useState(loadHidden);
  // what this page switched on or off, applied to the list the app has now: a feature hidden elsewhere stays hidden
  const shownHidden = useRef(hidden), hiding = useRef(0);
  const setHidden = useCallback(ids => {
    const was = shownHidden.current, on = was.filter(x => !ids.includes(x)), off = ids.filter(x => !was.includes(x));
    shownHidden.current = ids; setHiddenState(ids);
    hiding.current++;
    storeEdit('vt-hidden', text => {
      let v; try { v = JSON.parse(text); } catch { /* none yet */ }
      return JSON.stringify([...new Set([...(Array.isArray(v) ? v : []).filter(x => !on.includes(x)), ...off])]);
    }).catch(() => {}).then(() => { if (!--hiding.current) { const now = loadHidden(); shownHidden.current = now; setHiddenState(now); } });
  }, []);
  const [draft, setDraft] = useState({ title: '', description: '', comment: '', url: '', editSkill: null, jobId: '' });

  /* edit: {mine, def} -> {mine, def}, applied to the packs the app has now, so a pack added in another window stays */
  const skillEdits = useRef(0);
  const setSkills = useCallback(edit => {
    setSkillState(edit);
    skillEdits.current++;
    storeEdit('vt-skills', text => {
      let d; try { d = JSON.parse(text); } catch { /* none yet */ }
      return JSON.stringify(edit({ mine: cleanSkills(d?.mine), def: d?.def || {} }));
    }).finally(() => { if (!--skillEdits.current) setSkillState(loadSkills()); }).catch(() => {});
  }, []);
  const patchDraft = useCallback(p => setDraft(d => ({ ...d, ...(typeof p === 'function' ? p(d) : p) })), []);
  const refreshVoices = useCallback(async () => {
    const [piper, profiles] = await Promise.all([api('/api/library/installed').catch(() => []), api('/api/voices').catch(() => [])]);
    setVoices({ piper: piper || [], profiles: profiles || [] });
  }, []);

  useEffect(() => { refreshVoices(); }, [refreshVoices]);
  useEffect(() => {
    let alive = true;
    (async () => {
      while (alive) {
        try {
          const s = await api('/api/setup'), ready = s.state === 'ready';
          const text = fromServer(s.messageCode, s.messageArgs, s.message);
          setSetup({ ready, message: ready ? '' : (s.state === 'error' ? tx('INSTALLATION_ERROR') + ' ' : '') + text });
          if (ready || s.state !== 'installing') return;
        } catch { /* server still starting */ }
        await sleep(3000);
      }
    })();
    return () => { alive = false; };
  }, []);

  return <Ctx.Provider value={{ ...settings, ...nav, setup, voices, refreshVoices, skills, setSkills, draft, patchDraft, style, setStyle, videoPatch, setVideoPatch, config, setConfig, hidden, setHidden }}>{children}</Ctx.Provider>;
}

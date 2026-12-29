/* The built-in agents: ask them, set what each may do and spend, give them skills, take their data in and out. */
import { tx, named } from '../../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { api, download } from '../../lib/api.js';
import { Card, Area, Check, Select } from '../../components/ui.jsx';
import { SECTIONS } from '../../lib/sections.js';
import Tabs from '../../components/Tabs.jsx';
import BotsCard from './agent/bots/BotsCard.jsx';
import { openChat } from './agent/ChatWindow.jsx';

const AGENT_NUMBERS = [['maxSteps', tx('MAX_STEPS_PER_QUESTION')], ['maxTokens', tx('MAX_TOKENS_PER_REPLY')], ['history', tx('PAST_TURNS_SENT_ALONG')],
  ['dailyCalls', tx('AI_CALLS_PER_DAY')], ['dailyTokens', tx('TOKENS_PER_DAY_0_USE_GLOBAL')]];
// the groups of AgentActions.Catalogue (server): which kinds of app actions the agent may propose in the chat window
const ACT_GROUPS = [['open', tx('AGENT_ACT_GROUP_OPEN')], ['translate', tx('AGENT_ACT_GROUP_TRANSLATE')], ['download', tx('AGENT_ACT_GROUP_DOWNLOAD')], ['voice', tx('AGENT_ACT_GROUP_VOICE')],
  ['crawl', tx('AGENT_ACT_GROUP_CRAWL')], ['workflow', tx('AGENT_ACT_GROUP_WORKFLOW')]];
const LIMIT_NUMBERS = [['maxAgents', tx('MAXIMUM_NUMBER_OF_AGENTS')], ['dailyTokens', tx('TOKENS_PER_DAY_ALL_AGENTS')], ['priceIn', tx('PRICE_PER_1M_INPUT_TOKENS')],
  ['priceOut', tx('PRICE_PER_1M_OUTPUT_TOKENS')], ['dailyBudget', tx('DAILY_BUDGET_0_NOT_SET')]];

/* a form over a saved object: edited freely, sent when the button is pressed */
function Numbers({ fields, value, onChange, prefix }) {
  return <div className="grid">{fields.map(([k, label]) => <div key={k}><label className="f" htmlFor={prefix + k}>{label}</label>
    <input id={prefix + k} type="number" min="0" step="any" value={value[k]} onChange={e => onChange({ ...value, [k]: e.target.value })} /></div>)}</div>;
}
const numbers = (fields, o) => ({ ...o, ...Object.fromEntries(fields.map(([k]) => [k, Number(o[k]) || 0])) });

export default function AgentPage({ active }) {
  const [all, setAll] = useState(null); // {limits, agents, usage, tokens, cost}
  const [id, setId] = useState('');
  const [data, setData] = useState(null); // {agent, skills, memory, chat}
  const [config, setConfig] = useState(null);
  const [limits, setLimits] = useState(null);
  const [skill, setSkill] = useState({ id: '', name: '', text: '' });
  const [error, setError] = useState('');
  const [note, setNote] = useState('');
  const [at, setAt] = useState('pick'); // the card whose button was pressed: its answer shows there, not at the top of a long page
  const [tab, setTab] = useState('agent');
  const fail = e => setError(e.message);
  const filled = useRef(''); // the agent the form shows: a reload in the background must not undo what is being typed
  const picked = useRef(''); // a late answer for another agent must not fill this one's form

  const shown = useRef({ agent: null, limits: null }); // what the two forms were filled with: Save sends only what was changed since
  const overview = useCallback(() => api('/api/agent').then(x => { setAll(x); setLimits(old => old || (shown.current.limits = x.limits)); setId(old => x.agents.some(a => a.id === old) ? old : x.agents[0].id); }), []);
  const load = useCallback(one => api('/api/agent/agents/' + one).then(x => { if (one === picked.current) { setData(x); if (filled.current !== one) { filled.current = one; shown.current.agent = x.agent; setConfig(x.agent); } } }), []);
  useEffect(() => { if (active) overview().catch(fail); }, [active, overview]);
  useEffect(() => { if (active && id) { picked.current = id; setError(''); setNote(''); setAt('pick'); setSkill(k => k.id ? { id: '', name: '', text: '' } : k); load(id).catch(fail); } }, [active, id, load]);
  useEffect(() => { // a message sent from the chat window changes history, notes and usage
    const sent = () => { if (id) Promise.all([overview(), load(id)]).catch(fail); };
    window.addEventListener('vt-chat-sent', sent);
    return () => window.removeEventListener('vt-chat-sent', sent);
  }, [id, overview, load]);
  if (!all || !data || !config) return <Card title={tx('AGENT')}>{error ? <p className="err">{error}</p> : <p className="hint">{tx('DOWNLOADING')}</p>}</Card>;

  const url = '/api/agent/agents/' + id;
  const act = (promise, card = 'pick') => { setAt(card); setError(''); setNote(''); return promise.catch(fail); };
  const told = card => <div role="status">{at === card && note && <p className="ok">{note}</p>}{at === card && error && <div className="res err">{error}</div>}</div>;
  const refresh = () => Promise.all([overview(), load(id)]);
  /* only what the form changed since it was filled, onto the copy the app has now, with that copy's `seen` stamp: a value changed in
     another window stays, an agent deleted meanwhile is not made again (404), and one changed between the read and the write is
     refused (409 RECORD_CHANGED_ELSEWHERE): the app's message is shown and the form shows the app's copy, nothing is sent again */
  const changed = (fields, form, was) => { const a = numbers(fields, form), b = numbers(fields, was || {}); return Object.fromEntries(Object.keys(a).filter(k => k !== 'seen' && JSON.stringify(a[k]) !== JSON.stringify(b[k])).map(k => [k, a[k]])); };
  const reread = what => e => { if (e.status === 404 || e.status === 409) (what === 'limits' ? api('/api/agent').then(x => { setAll(x); setLimits(shown.current.limits = x.limits); }) : (filled.current = '', refresh())).catch(() => {}); throw e; };
  const saveConfig = () => act(api(url).then(x => api('/api/agent/agents', { body: { ...x.agent, ...changed(AGENT_NUMBERS, config, shown.current.agent) } }))
    .then(() => { filled.current = ''; return refresh(); }, reread('config')).then(() => setNote(tx('SAVED'))), 'config');
  const saveLimits = () => act(api('/api/agent').then(x => api('/api/agent/limits', { method: 'PUT', body: { ...x.limits, ...changed(LIMIT_NUMBERS, limits, shown.current.limits) } }))
    .then(x => { setAll(x); setLimits(shown.current.limits = x.limits); setNote(tx('SAVED')); }, reread('limits')), 'limits');
  const remove = (what, row, question) => { if (confirm(question)) act(api(`${url}/${what}/${row}`, { method: 'DELETE' }).then(setData), what); };
  const create = () => act(api('/api/agent/agents', { body: { id: '', name: tx('AGENT') + ' ' + (all.agents.length + 1) } }).then(a => overview().then(() => setId(a.id))));
  const removeAgent = () => { if (confirm(tx('DELETE_AGENT_ALONG_SKILLS_MEMORY_HISTORY', data.agent.name))) act(api(url, { method: 'DELETE' }).then(overview)); };
  const exportData = (one, name) => act(api('/api/agent/export' + (one ? '?id=' + id : '')).then(x => download(name, JSON.stringify(x, null, 1))), 'io');
  const importFile = async e => {
    const file = e.target.files[0]; e.target.value = '';
    if (!file || !confirm(tx('SKILL_FILE_INSTRUCTIONS_AGENT_WILL_FOLLOW'))) return;
    act(file.text().then(t => {
      const d = JSON.parse(t); // a skill package from the Skill AI tab is a plain list
      return api('/api/agent/import?into=' + id, { body: Array.isArray(d) ? { skills: d } : d });
    }).then(r => refresh().then(() => setNote(r.skipped ? tx('IMPORTED_AGENTS_SKIPPED_BECAUSE_LIMIT_REACHED', r.skipped) : tx('IMPORTED')))), 'io');
  };
  const mine = all.usage.find(u => u.agent === id);

  return <>
    <Tabs id="ag" label={tx('AGENT_TABS')} tabs={[['agent', tx('AGENT')], ['bots', tx('AGENT_TAB_BOTS')]]} on={tab} setOn={setTab}>
    <div hidden={tab !== 'agent'}>
    <Card title={tx('AGENT')} id="ag-pick">
      <label className="f" htmlFor="ag-agent">{tx('IN_USE')}</label>
      <Select id="ag-agent" value={id} onChange={setId} options={all.agents.map(a => [a.id, a.name + (a.enabled ? '' : ' ' + tx('OFF'))])} />
      <div className="pathrow" style={{ marginTop: 10 }}>
        <button type="button" className="pick" id="ag-new" disabled={all.agents.length >= all.limits.maxAgents} onClick={create}>{tx('ADD_AGENT')}</button>
        {all.agents.length > 1 && <button type="button" className="pick" onClick={removeAgent}>{tx('DELETE_THIS_AGENT')}</button>}
      </div>
      <p className="hint">{tx('TODAY_TOKENS_AGENT_HAS_CALLED_AI', all.tokens.toLocaleString(document.documentElement.lang || 'vi'), all.limits.priceIn + all.limits.priceOut > 0 && ' ' + tx('ESTIMATED', all.cost.toFixed(4)), mine?.calls ?? 0, data.agent.dailyCalls)}</p>
      {told('pick')}
    </Card>
    <Card title={tx('CHAT')} id="ag-chat">
      <p className="hint">{tx('MESSAGES_HISTORY_CHAT_WINDOW_CAN_OPENED', data.chat.length)}</p>
      <div className="pathrow">
        <button type="button" className="btn pri" id="ag-open" onClick={() => openChat(id)}>{tx('OPEN_CHAT_WINDOW')}</button>
        {data.chat.length > 0 && <button type="button" className="pick" onClick={() => remove('chat', 'all', tx('DELETE_ENTIRE_Q_HISTORY'))}>{tx('CLEAR_HISTORY')}</button>}
      </div>
      {told('chat')}
    </Card>
    <Card title={tx('AGENT_PERMISSIONS_AND_LIMITS')} id="ag-config">
      <label className="f" htmlFor="ag-name">{tx('NAME')}</label><input id="ag-name" type="text" maxLength="40" value={config.name} onChange={e => setConfig({ ...config, name: e.target.value })} />
      <label className="f" htmlFor="ag-mode">{tx('CHOOSE_MODEL')}</label>
      <Select id="ag-mode" value={config.autoModel ? 'auto' : 'manual'} onChange={v => setConfig({ ...config, autoModel: v === 'auto' })}
        options={[['manual', tx('MANUAL_ALWAYS_USE_ONE_MODEL')], ['auto', tx('AUTOMATIC_AGENT_SWITCHES_STRONG_MODEL_HARD')]]} />
      <label className="f" htmlFor="ag-model">{tx('LEAVE_EMPTY_FOLLOW_GENERAL_SETTINGS', config.autoModel ? tx('REGULAR_CHEAP_MODEL') : tx('MODEL'))}</label><input id="ag-model" type="text" value={config.model} onChange={e => setConfig({ ...config, model: e.target.value })} />
      {config.autoModel && <><label className="f" htmlFor="ag-strong">{tx('STRONG_MODEL_SAME_PROVIDER_REQUIRED_AUTO')}</label>
        <input id="ag-strong" type="text" value={config.strongModel} onChange={e => setConfig({ ...config, strongModel: e.target.value })} /></>}
      <div className="checks">
        {[['enabled', tx('ON')], ['canRemember', tx('CAN_WRITE_MEMORY')], ['canSearch', tx('CAN_SEARCH_MEMORY')]].map(([k, label]) =>
          <Check key={k} checked={config[k]} onChange={v => setConfig({ ...config, [k]: v })}>{label}</Check>)}
      </div>
      <label className="f" id="ag-sections-l" style={{ marginTop: 10 }}>{tx('APP_ITEMS_AGENT_MAY_READ')}</label>
      <div className="checks" id="ag-sections" role="group" aria-labelledby="ag-sections-l">
        {SECTIONS.map(([k, label]) => <Check key={k} checked={(config.sections || []).includes(k)}
          onChange={v => setConfig({ ...config, sections: v ? [...(config.sections || []), k] : config.sections.filter(x => x !== k) })}>{label}</Check>)}
      </div>
      <p className="hint">{tx('AGENT_CAN_ONLY_READ_THESE_ITEMS')}</p>
      <div className="checks" id="ag-act"><Check checked={!!config.canAct} onChange={v => setConfig({ ...config, canAct: v })}>{tx('AGENT_ACT_CAN_PROPOSE')}</Check></div>
      {config.canAct && <div className="checks" id="ag-act-groups" role="group" aria-label={tx('AGENT_ACT_CAN_PROPOSE')}>
        {ACT_GROUPS.map(([k, label]) => <Check key={k} checked={(config.actGroups || []).includes(k)}
          onChange={v => setConfig({ ...config, actGroups: v ? [...(config.actGroups || []), k] : config.actGroups.filter(x => x !== k) })}>{label}</Check>)}
      </div>}
      {config.canAct && !config.actGroups?.length && <p className="warn" id="ag-act-none">{tx('AGENT_ACT_PICK_A_GROUP')}</p>}
      <p className="hint">{tx('AGENT_ACT_CAN_PROPOSE_HINT')}</p>
      <Numbers fields={AGENT_NUMBERS} value={config} onChange={setConfig} prefix="ag-" />
      <div className="actions"><button type="button" className="pick" id="ag-config-save" aria-label={named(tx('SAVE'), tx('AGENT_PERMISSIONS_AND_LIMITS'))}
        onClick={saveConfig}>{tx('SAVE')}</button></div>
      {told('config')}
    </Card>
    <Card title={tx('GLOBAL_LIMITS_AND_COSTS')} id="ag-limits">
      <Numbers fields={LIMIT_NUMBERS} value={limits} onChange={setLimits} prefix="al-" />
      <div className="actions"><button type="button" className="pick" id="ag-limits-save" aria-label={named(tx('SAVE'), tx('GLOBAL_LIMITS_AND_COSTS'))}
        onClick={saveLimits}>{tx('SAVE')}</button></div>
      {told('limits')}
      <p className="hint">{tx('ONCE_LIMIT_REACHED_AGENT_STOPS_CALLING')}</p>
    </Card>
    <Card title={tx('MEMORY')} id="ag-memory">
      {data.memory.length === 0 && <p className="hint">{tx('NOTHING_YET')}</p>}
      {data.memory.map(n => <div className="voice-item" key={n.id}><div translate="no">{n.text}</div>
        <button type="button" className="pick" aria-label={named(tx('DELETE'), n.text.slice(0, 60))} onClick={() => remove('memory', n.id, tx('DELETE_THIS_MEMORY'))}>{tx('DELETE')}<span translate="no" style={{ display: 'none' }}>{n.text.slice(0, 60)}</span></button></div>)}
      {told('memory')}
    </Card>
    <Card title={tx('AGENT_SKILLS')} id="ag-skills">
      {data.skills.map(k => <div className="voice-item" key={k.id}><div translate="no"><b translate="no">{k.name}</b><div className="hint" translate="no">{k.text}</div></div>
        <div><button type="button" className="pick" aria-label={named(tx('EDIT'), k.name)} onClick={() => { setSkill(k); document.getElementById('ag-skill-name').focus(); }}>{tx('EDIT')}<span translate="no" style={{ display: 'none' }}>{k.name}</span></button> <button type="button" className="pick" aria-label={named(tx('DELETE'), k.name)} onClick={() => remove('skill', k.id, (tx('DELETE_SKILL') + ' ') + k.name + '?')}>{tx('DELETE')}<span translate="no" style={{ display: 'none' }}>{k.name}</span></button></div></div>)}
      <label className="f" htmlFor="ag-skill-name">{tx('SKILL_NAME')}</label><input id="ag-skill-name" type="text" maxLength="60" value={skill.name} onChange={e => setSkill({ ...skill, name: e.target.value })} />
      <label className="f" htmlFor="ag-skill">{tx('CONTENT')}</label><Area id="ag-skill" rows="4" value={skill.text} onChange={v => setSkill({ ...skill, text: v })} maxLength="4000" />
      <button type="button" className="pick" id="ag-save" style={{ marginTop: 10 }} disabled={!skill.name.trim() || !skill.text.trim()}
        onClick={() => act(api(url + '/skills', { body: skill }).then(x => { setData(x); setSkill({ id: '', name: '', text: '' }); setNote(tx('SAVED')); }), 'skill')}>{tx('SAVE_SKILL')}</button>
      {told('skill')}
    </Card>
    <Card title={tx('IMPORT_EXPORT')} id="ag-io">
      <div className="pathrow">
        <button type="button" className="pick" id="ag-export" onClick={() => exportData(true, 'agent-data.json')}>{tx('EXPORT_THIS_AGENT')}</button>
        <button type="button" className="pick" onClick={() => exportData(false, 'agents-data.json')}>{tx('EXPORT_ALL')}</button>
        <button type="button" className="pick" onClick={() => download('agent-skills.json', JSON.stringify(data.skills, null, 1))}>{tx('EXPORT_SKILLS_ONLY')}</button>
      </div>
      <label className="f" htmlFor="ag-import">{tx('IMPORT_JSON')}</label><input type="file" id="ag-import" accept=".json,application/json" onChange={importFile} />
      <p className="hint">{tx('EXPORT_CONTAINS_SKILLS_MEMORY_HISTORY_NO')}</p>
      {told('io')}
    </Card>
    </div>
    <div hidden={tab !== 'bots'}><BotsCard active={active} agents={all.agents} /></div>
    </Tabs>
  </>;
}

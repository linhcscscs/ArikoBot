/* The built-in agents: ask them, set what each may do and spend, give them skills, take their data in and out. */
import { tx, named } from '../../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { api, download } from '../../lib/api.js';
import { Button, Card, Area, ErrorBanner, Select, StatusBadge, Toolbar } from '../../components/ui.jsx';
import { I } from '../../shell/Icon.jsx';
import Tabs from '../../components/Tabs.jsx';
import BotsCard from './agent/bots/BotsCard.jsx';
import { openChat } from './agent/ChatWindow.jsx';
import AgentConfigCard, { AGENT_NUMBERS, LIMIT_NUMBERS } from './agent/AgentConfigCard.jsx';

const numbers = (fields, o) => ({ ...o, ...Object.fromEntries(fields.map(([k]) => [k, Number(o[k]) || 0])) });

export default function AgentPage({ active }) {
  const [all, setAll] = useState(null);
  const [id, setId] = useState('');
  const [data, setData] = useState(null);
  const [config, setConfig] = useState(null);
  const [limits, setLimits] = useState(null);
  const [skill, setSkill] = useState({ id: '', name: '', text: '' });
  const [error, setError] = useState('');
  const [note, setNote] = useState('');
  const [at, setAt] = useState('pick');
  const [tab, setTab] = useState('agent');
  const fail = e => setError(e.message);
  const filled = useRef(''), picked = useRef('');
  const shown = useRef({ agent: null, limits: null });

  const overview = useCallback(() => api('/api/agent').then(x => { setAll(x); setLimits(old => old || (shown.current.limits = x.limits)); setId(old => x.agents.some(a => a.id === old) ? old : x.agents[0].id); }), []);
  const load = useCallback(one => api('/api/agent/agents/' + one).then(x => { if (one === picked.current) { setData(x); if (filled.current !== one) { filled.current = one; shown.current.agent = x.agent; setConfig(x.agent); } } }), []);
  useEffect(() => { if (active) overview().catch(fail); }, [active, overview]);
  useEffect(() => { if (active && id) { picked.current = id; setError(''); setNote(''); setAt('pick'); setSkill(k => k.id ? { id: '', name: '', text: '' } : k); load(id).catch(fail); } }, [active, id, load]);
  useEffect(() => {
    const sent = () => { if (id) Promise.all([overview(), load(id)]).catch(fail); };
    window.addEventListener('vt-chat-sent', sent);
    return () => window.removeEventListener('vt-chat-sent', sent);
  }, [id, overview, load]);
  if (!all || !data || !config) return <Card title={tx('AGENT')}>{error ? <ErrorBanner error={error} onRetry={() => overview().catch(fail)} /> : <p className="hint">{tx('DOWNLOADING')}</p>}</Card>;

  const url = '/api/agent/agents/' + id;
  const act = (promise, card = 'pick') => { setAt(card); setError(''); setNote(''); return promise.catch(fail); };
  const told = card => <div role="status">{at === card && note && <p className="ok">{note}</p>}{at === card && error && <ErrorBanner error={error} />}</div>;
  const refresh = () => Promise.all([overview(), load(id)]);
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
      const d = JSON.parse(t);
      return api('/api/agent/import?into=' + id, { body: Array.isArray(d) ? { skills: d } : d });
    }).then(r => refresh().then(() => setNote(r.skipped ? tx('IMPORTED_AGENTS_SKIPPED_BECAUSE_LIMIT_REACHED', r.skipped) : tx('IMPORTED')))), 'io');
  };
  const mine = all.usage.find(u => u.agent === id);

  return <Tabs id="ag" label={tx('AGENT_TABS')} tabs={[['agent', tx('AGENT')], ['bots', tx('AGENT_TAB_BOTS')]]} on={tab} setOn={setTab}>
    <div hidden={tab !== 'agent'}>
      <Card title={tx('AGENT')} id="ag-pick">
        <label className="f" htmlFor="ag-agent">{tx('IN_USE')}</label>
        <Select id="ag-agent" value={id} onChange={setId} options={all.agents.map(a => [a.id, a.name + (a.enabled ? '' : ' ' + tx('OFF'))])} />
        <Toolbar style={{ marginTop: 10 }} left={<>
          <Button id="ag-new" icon={I.plus} disabled={all.agents.length >= all.limits.maxAgents} onClick={create}>{tx('ADD_AGENT')}</Button>
          {all.agents.length > 1 && <Button variant="danger" icon={I.trash} onClick={removeAgent}>{tx('DELETE_THIS_AGENT')}</Button>}
        </>} right={<StatusBadge tone={data.agent.enabled ? 'ok' : 'neutral'}>{data.agent.enabled ? tx('ON') : tx('OFF')}</StatusBadge>} />
        <p className="hint">{tx('TODAY_TOKENS_AGENT_HAS_CALLED_AI', all.tokens.toLocaleString(document.documentElement.lang || 'vi'), all.limits.priceIn + all.limits.priceOut > 0 && ' ' + tx('ESTIMATED', all.cost.toFixed(4)), mine?.calls ?? 0, data.agent.dailyCalls)}</p>
        {told('pick')}
      </Card>
      <Card title={tx('CHAT')} id="ag-chat">
        <p className="hint">{tx('MESSAGES_HISTORY_CHAT_WINDOW_CAN_OPENED', data.chat.length)}</p>
        <Toolbar left={<Button variant="accent" id="ag-open" icon={I.chat} onClick={() => openChat(id)}>{tx('OPEN_CHAT_WINDOW')}</Button>}
          right={data.chat.length > 0 && <Button variant="danger" size="sm" icon={I.trash} onClick={() => remove('chat', 'all', tx('DELETE_ENTIRE_Q_HISTORY'))}>{tx('CLEAR_HISTORY')}</Button>} />
        {told('chat')}
      </Card>
      <AgentConfigCard config={config} setConfig={setConfig} limits={limits} setLimits={setLimits} saveConfig={saveConfig} saveLimits={saveLimits} told={told} />
      <Card title={tx('MEMORY')} id="ag-memory">
        {data.memory.length === 0 && <p className="hint">{tx('NOTHING_YET')}</p>}
        {data.memory.map(n => <div className="voice-item" key={n.id}><div translate="no">{n.text}</div>
          <Button size="sm" variant="danger" aria-label={named(tx('DELETE'), n.text.slice(0, 60))} onClick={() => remove('memory', n.id, tx('DELETE_THIS_MEMORY'))}>{tx('DELETE')}<span translate="no" style={{ display: 'none' }}>{n.text.slice(0, 60)}</span></Button></div>)}
        {told('memory')}
      </Card>
      <Card title={tx('AGENT_SKILLS')} id="ag-skills">
        {data.skills.map(k => <div className="voice-item" key={k.id}><div translate="no"><b translate="no">{k.name}</b><div className="hint" translate="no">{k.text}</div></div>
          <div><Button size="sm" aria-label={named(tx('EDIT'), k.name)} onClick={() => { setSkill(k); document.getElementById('ag-skill-name').focus(); }}>{tx('EDIT')}<span translate="no" style={{ display: 'none' }}>{k.name}</span></Button>{' '}
            <Button size="sm" variant="danger" aria-label={named(tx('DELETE'), k.name)} onClick={() => remove('skill', k.id, (tx('DELETE_SKILL') + ' ') + k.name + '?')}>{tx('DELETE')}<span translate="no" style={{ display: 'none' }}>{k.name}</span></Button></div></div>)}
        <label className="f" htmlFor="ag-skill-name">{tx('SKILL_NAME')}</label>
        <input id="ag-skill-name" type="text" maxLength="60" value={skill.name} onChange={e => setSkill({ ...skill, name: e.target.value })} />
        <label className="f" htmlFor="ag-skill">{tx('CONTENT')}</label>
        <Area id="ag-skill" rows="4" value={skill.text} onChange={v => setSkill({ ...skill, text: v })} maxLength="4000" />
        <Button id="ag-save" style={{ marginTop: 10 }} disabled={!skill.name.trim() || !skill.text.trim()}
          onClick={() => act(api(url + '/skills', { body: skill }).then(x => { setData(x); setSkill({ id: '', name: '', text: '' }); setNote(tx('SAVED')); }), 'skill')}>{tx('SAVE_SKILL')}</Button>
        {told('skill')}
      </Card>
      <Card title={tx('IMPORT_EXPORT')} id="ag-io">
        <div className="pathrow">
          <Button size="sm" id="ag-export" icon={I.download} onClick={() => exportData(true, 'agent-data.json')}>{tx('EXPORT_THIS_AGENT')}</Button>
          <Button size="sm" icon={I.download} onClick={() => exportData(false, 'agents-data.json')}>{tx('EXPORT_ALL')}</Button>
          <Button size="sm" icon={I.download} onClick={() => download('agent-skills.json', JSON.stringify(data.skills, null, 1))}>{tx('EXPORT_SKILLS_ONLY')}</Button>
        </div>
        <label className="f" htmlFor="ag-import">{tx('IMPORT_JSON')}</label><input type="file" id="ag-import" accept=".json,application/json" onChange={importFile} />
        <p className="hint">{tx('EXPORT_CONTAINS_SKILLS_MEMORY_HISTORY_NO')}</p>
        {told('io')}
      </Card>
    </div>
    <div hidden={tab !== 'bots'}><BotsCard active={active} agents={all.agents} /></div>
  </Tabs>;
}

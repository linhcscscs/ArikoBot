/* Which agent answers for this bot and which of its skills it may use (one tab); with which AI (another). */
import { tx } from '../../../../i18n/core.js';
import { useEffect, useState } from 'react';
import { api } from '../../../../lib/api.js';
import { PROVIDERS } from '../../../../lib/providers.js';
import { Check, Field, Select, Text } from '../../../../components/ui.jsx';

export function BotSkills({ f, set, agents }) {
  const [skills, setSkills] = useState([]);
  useEffect(() => { api('/api/agent/agents/' + encodeURIComponent(f.agent)).then(x => setSkills(x.skills || [])).catch(() => setSkills([])); }, [f.agent]);
  const mine = f.skills || [];
  return <>
    <h4>{tx('SKILLS')}</h4>
    <div className="grid"><Field label={tx('AGENT_REPLY')}><Select id="bot-agent" value={f.agent} onChange={v => { set('agent')(v); set('skills')(null); }} options={agents.map(a => [a.id, a.name])} /></Field></div>
    <Check checked={!f.skills} onChange={v => set('skills')(v ? null : skills.map(s => s.id))}>{tx('USE_EVERY_SKILL_OF_THE_AGENT')}</Check>
    {f.skills && <div className="checks" id="bot-skills">{skills.length === 0 ? <p className="hint">{tx('NOTHING_YET')}</p>
      : skills.map(s => <Check key={s.id} small checked={mine.includes(s.id)} onChange={v => set('skills')(v ? [...mine, s.id] : mine.filter(x => x !== s.id))}><span translate="no">{s.name}</span></Check>)}</div>}
    <p className="hint">{tx('A_BOT_NEVER_GETS_MORE_THAN_ITS_AGENT')}</p>
  </>;
}

export function BotAi({ f, set, hasKey, secret, setSecret }) {
  return <>
    <h4>AI</h4>
    <div className="grid">
      <Field label={tx('AI_PROVIDER')}><Select id="bot-provider" value={f.provider} onChange={set('provider')} options={PROVIDERS} /></Field>
      <Field label={tx('MODEL_EMPTY_DEFAULT')}><Text value={f.model} onChange={set('model')} /></Field>
      <Field label={tx('BASE_URL_OPTIONAL')}><Text value={f.url} onChange={set('url')} /></Field>
    </div>
    {f.provider !== 'ollama' && <><label className="f" htmlFor="bot-key">{tx('API_KEY_BOT_STORED_ENCRYPTED_MACHINE')}{hasKey && ' ' + tx('SAVED_2')}</label>
      <input id="bot-key" type="password" autoComplete="off" value={secret} onChange={e => setSecret(e.target.value)} placeholder={hasKey ? tx('ENTER_TO_REPLACE') : ''} /></>}
  </>;
}

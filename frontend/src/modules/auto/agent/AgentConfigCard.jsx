/* Agent permissions, model routing, action groups, and global limits cards. */
import { tx, named } from '../../../i18n/core.js';
import { Button, Card, Check, Select } from '../../../components/ui.jsx';
import { SECTIONS } from '../../../lib/sections.js';

export const AGENT_NUMBERS = [['maxSteps', tx('MAX_STEPS_PER_QUESTION')], ['maxTokens', tx('MAX_TOKENS_PER_REPLY')], ['history', tx('PAST_TURNS_SENT_ALONG')],
  ['dailyCalls', tx('AI_CALLS_PER_DAY')], ['dailyTokens', tx('TOKENS_PER_DAY_0_USE_GLOBAL')]];
export const ACT_GROUPS = [['open', tx('AGENT_ACT_GROUP_OPEN')], ['translate', tx('AGENT_ACT_GROUP_TRANSLATE')], ['download', tx('AGENT_ACT_GROUP_DOWNLOAD')], ['voice', tx('AGENT_ACT_GROUP_VOICE')],
  ['crawl', tx('AGENT_ACT_GROUP_CRAWL')], ['workflow', tx('AGENT_ACT_GROUP_WORKFLOW')]];
export const LIMIT_NUMBERS = [['maxAgents', tx('MAXIMUM_NUMBER_OF_AGENTS')], ['dailyTokens', tx('TOKENS_PER_DAY_ALL_AGENTS')], ['priceIn', tx('PRICE_PER_1M_INPUT_TOKENS')],
  ['priceOut', tx('PRICE_PER_1M_OUTPUT_TOKENS')], ['dailyBudget', tx('DAILY_BUDGET_0_NOT_SET')]];

function Numbers({ fields, value, onChange, prefix }) {
  return <div className="grid">{fields.map(([k, label]) => <div key={k}><label className="f" htmlFor={prefix + k}>{label}</label>
    <input id={prefix + k} type="number" min="0" step="any" value={value[k]} onChange={e => onChange({ ...value, [k]: e.target.value })} /></div>)}</div>;
}

export default function AgentConfigCard({ config, setConfig, limits, setLimits, saveConfig, saveLimits, told }) {
  return <>
    <Card title={tx('AGENT_PERMISSIONS_AND_LIMITS')} id="ag-config">
      <label className="f" htmlFor="ag-name">{tx('NAME')}</label>
      <input id="ag-name" type="text" maxLength="40" value={config.name} onChange={e => setConfig({ ...config, name: e.target.value })} />
      <label className="f" htmlFor="ag-mode">{tx('CHOOSE_MODEL')}</label>
      <Select id="ag-mode" value={config.autoModel ? 'auto' : 'manual'} onChange={v => setConfig({ ...config, autoModel: v === 'auto' })}
        options={[['manual', tx('MANUAL_ALWAYS_USE_ONE_MODEL')], ['auto', tx('AUTOMATIC_AGENT_SWITCHES_STRONG_MODEL_HARD')]]} />
      <label className="f" htmlFor="ag-model">{tx('LEAVE_EMPTY_FOLLOW_GENERAL_SETTINGS', config.autoModel ? tx('REGULAR_CHEAP_MODEL') : tx('MODEL'))}</label>
      <input id="ag-model" type="text" value={config.model} onChange={e => setConfig({ ...config, model: e.target.value })} />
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
      <div className="actions"><Button id="ag-config-save" aria-label={named(tx('SAVE'), tx('AGENT_PERMISSIONS_AND_LIMITS'))} onClick={saveConfig}>{tx('SAVE')}</Button></div>
      {told('config')}
    </Card>
    <Card title={tx('GLOBAL_LIMITS_AND_COSTS')} id="ag-limits">
      <Numbers fields={LIMIT_NUMBERS} value={limits} onChange={setLimits} prefix="al-" />
      <div className="actions"><Button id="ag-limits-save" aria-label={named(tx('SAVE'), tx('GLOBAL_LIMITS_AND_COSTS'))} onClick={saveLimits}>{tx('SAVE')}</Button></div>
      {told('limits')}
      <p className="hint">{tx('ONCE_LIMIT_REACHED_AGENT_STOPS_CALLING')}</p>
    </Card>
  </>;
}

/* One bot, in tabs: switch, token and the check that reads what the token can reach; then channels, people, skills, AI, notices and the log.
   Everything but the people list and the log is kept in the form until Save, which stays below the tabs. */
import { tx, fromServer } from '../../../../i18n/core.js';
import { useRef, useState } from 'react';
import { api } from '../../../../lib/api.js';
import { Check, Field, Msg, Text } from '../../../../components/ui.jsx';
import { DiscordChannels, DiscordRoles } from './DiscordSteps.jsx';
import BotPeople from './BotPeople.jsx';
import { BotAi, BotSkills } from './BotAi.jsx';
import BotNotify from './BotNotify.jsx';
import BotLog from './BotLog.jsx';
import BotManager from './BotManager.jsx';
import Tabs from '../../../../components/Tabs.jsx';
import './bots.css';

export default function BotEditor({ d, agents, onChange, onGone }) {
  const [f, setF] = useState(d.bot);
  const [secret, setSecret] = useState({ token: '', key: '' });
  const [msg, setMsg] = useState(null);
  const [info, setInfo] = useState(null); // what the last check found
  const [leave, setLeave] = useState(false);
  const [tab, setTab] = useState('overview');
  const discord = f.platform === 'discord', url = '/api/bots/' + f.id;
  const set = k => v => setF(o => ({ ...o, [k]: v }));
  const fail = e => setMsg({ text: e.message });
  const typed = k => secret[k].trim() || null; // an empty box keeps what is stored
  /* the bot as the app has it right now, with what this form changed since it was filled: a user removed or the bot switched off
     in another window stays so. null: the bot was deleted meanwhile, and is not made again */
  const shown = useRef(d.bot); // what the form was filled with
  /* with the `seen` stamp of that copy: a change made elsewhere between this read and the save is refused (409 RECORD_CHANGED_ELSEWHERE,
     404 NO_SUCH_BOT), said, and the form keeps what was typed: the next Save reads the app's copy again */
  const fresh = async edit => {
    const now = (await api('/api/bots/list')).bots.find(b => b.bot.id === f.id);
    if (!now) { setMsg({ text: tx('NO_SUCH_BOT') }); return null; }
    return { bot: edit(now.bot), seen: now.seen };
  };
  const changed = () => Object.fromEntries(Object.keys(f).filter(k => k !== 'users' && JSON.stringify(f[k]) !== JSON.stringify(shown.current[k])).map(k => [k, f[k]]));
  const put = (b, secrets) => b && api(url, { method: 'PUT', body: { ...b, ...secrets } });
  const save = () => fresh(now => ({ ...now, ...changed() })).then(b => put(b, { token: typed('token'), key: typed('key') }))
    .then(x => { if (!x) return; onChange(x); shown.current = x.bot; setF(x.bot); setSecret({ token: '', key: '' }); setMsg({ ok: true, text: tx('SAVED') }); }).catch(fail);
  // people are saved at once and on their own, so what is being typed in the form stays as it is; edit: the list the app has -> new list
  const saveUsers = edit => fresh(now => ({ ...now, users: edit(now.users || []) })).then(b => put(b))
    .then(x => { if (!x) return false; onChange(x); shown.current = { ...shown.current, users: x.bot.users }; setF(o => ({ ...o, users: x.bot.users })); setMsg(null); return true; }).catch(fail);
  // a typed token that Discord or Telegram accepts is kept, so the next steps can use it
  const check = () => api(url + '/check', { body: { token: typed('token') } }).then(x => { setInfo(x); return typed('token') ? save() : setMsg(null); }).catch(e => { setInfo(null); fail(e); });
  const test = channel => api(url + '/test', { body: { channel } }).then(() => setMsg({ ok: true, text: tx('TEST_MESSAGE_SENT') })).catch(fail);
  const remove = () => confirm(tx(leave ? 'DELETE_BOT_LEAVE_ALL_SERVERS' : 'DELETE_BOT_FORGET_ITS_TOKEN', f.name))
    && api(url + (leave ? '?leave=true' : ''), { method: 'DELETE' }).then(onGone).catch(fail);
  const agent = agents.find(a => a.id === f.agent);
  const state = fromServer(d.stateCode, d.stateArgs, d.state);
  const tabs = [['overview', tx('OVERVIEW')], ...(discord ? [['channels', tx('BOT_TAB_CHANNELS')]] : []), ['people', tx('BOT_TAB_PEOPLE')],
    ['skills', tx('BOT_TAB_SKILLS')], ['ai', 'AI'], ['notify', tx('BOT_TAB_NOTIFY')], ['log', tx('BOT_TAB_LOG')]];

  return <div id="bot-editor">
    <h4 translate="no">{f.name} {state && <span className="hint">· {state}</span>}</h4>
    <Tabs id="bot" label={tx('BOT_SECTIONS')} tabs={tabs} on={tab} setOn={setTab}>
      {tab === 'overview' && <>
        <div className="grid"><Field label={tx('BOT_NAME')}><Text id="bot-name" value={f.name} maxLength="40" onChange={set('name')} /></Field></div>
        <Check checked={f.enabled} onChange={set('enabled')}>{tx(discord ? 'ENABLE_DISCORD' : 'ENABLE_TELEGRAM')}</Check>
        {discord ? <p className="hint"><b>{tx('STEP', 1)}</b> {tx('PASTE_BOT_TOKEN_THEN_CLICK_CHECK')}</p> : null}
        <details><summary>{tx(discord ? 'WHERE_TO_GET_THE_TOKEN' : 'GUIDE')}</summary>{discord ? <ol>
          <li>{tx('GO_SECTION_COPY_TOKEN', <b>discord.com/developers/applications</b>, <b>New Application</b>, <b>Bot</b>, <b>Reset Token</b>)}</li>
          <li>{tx('ALSO_BOT_SECTION_ENABLE_SAVE', <b>Message Content Intent</b>)}</li>
        </ol> : <ol>
          <li>{tx('TELEGRAM_OPEN_SEND_CHOOSE_NAME_THEN', <b>@BotFather</b>, <code>/newbot</code>, <code>bot</code>)}</li>
          <li>{tx('BOTFATHER_RETURNS_TOKEN_LIKE_PASTE_BELOW', <code>123456:ABC…</code>)}</li>
          <li>{tx('OPEN_BOT_JUST_CREATED_PRESS_SEND', <b>Start</b>)}</li>
          <li>{tx('IF_SET_ID_AS_CLICK_SAVE', <b>Admin</b>)}</li>
        </ol>}</details>
        <label className="f" htmlFor="bot-token">Bot token{d.hasToken && ' ' + tx('SAVED_2')}</label>
        <div className="pathrow">
          <input id="bot-token" type="password" autoComplete="off" value={secret.token} onChange={e => setSecret({ ...secret, token: e.target.value })} placeholder={d.hasToken ? tx('ENTER_TO_REPLACE') : ''} />
          <button type="button" className="pick" id="bot-check" disabled={!d.hasToken && !secret.token.trim()} onClick={check}>{tx('CHECK')}</button>
        </div>
        {info && <p className="ok" id="bot-checked">{tx('TOKEN_WORKS_BOT', info.bot.name)}</p>}
        {discord && info && <p className="hint">{tx('BOT_NEXT_CHANNELS_TAB')}</p>}
        {!discord && <BotManager f={f} set={set} d={d} info={info} onChange={x => { onChange(x); setF(o => ({ ...o, ...x.bot })); }} setMsg={setMsg} fail={fail} />}
        <div className="pathrow" style={{ marginTop: 14 }}>
          <button type="button" className="pick" id="bot-delete" onClick={remove}>{tx('DELETE_THIS_BOT')}</button>
        </div>
        {discord && <Check small checked={leave} onChange={setLeave}>{tx('WHEN_DELETING_LEAVE_EVERY_SERVER_FIRST')}</Check>}
      </>}
      {tab === 'channels' && discord && <DiscordChannels f={f} setF={setF} info={info} test={d.hasToken ? test : null} />}
      {tab === 'people' && <>
        <h4>{tx('OTHERS_ALLOWED_CHAT_AGENT')}</h4>
        <BotPeople f={f} d={d} info={info} agent={agent} setAdmin={v => { set('admin')(v); setMsg({ ok: true, text: tx('ADMIN_ID_FILLED_CLICK_SAVE_APPLY') }); }} typeAdmin={set('admin')} saveUsers={saveUsers} fail={fail} />
        {discord && <DiscordRoles f={f} setF={setF} info={info} agent={agent} />}
      </>}
      {tab === 'skills' && <BotSkills f={f} set={set} agents={agents} />}
      {tab === 'ai' && <BotAi f={f} set={set} hasKey={d.hasKey} secret={secret.key} setSecret={v => setSecret({ ...secret, key: v })} />}
      {tab === 'notify' && <BotNotify f={f} set={set} />}
      {tab === 'log' && <BotLog id={f.id} />}
    </Tabs>

    {tab !== 'log' && <div className="pathrow" style={{ marginTop: 14 }}>
      <button type="button" className="btn pri" id="bot-save" onClick={save}>{tx('SAVE')}</button>
    </div>}
    <Msg msg={msg} />
  </div>;
}

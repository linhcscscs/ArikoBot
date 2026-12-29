/* The Telegram and Discord bots that let people chat with an agent: the list, adding one, and the editor of the chosen one. */
import { tx, fromServer } from '../../../../i18n/core.js';
import { useCallback, useEffect, useState } from 'react';
import { api } from '../../../../lib/api.js';
import { Card, Msg, Select } from '../../../../components/ui.jsx';
import BotEditor from './BotEditor.jsx';

const PLATFORMS = [['telegram', 'Telegram'], ['discord', 'Discord']];

export default function BotsCard({ active, agents }) {
  const [list, setList] = useState(null);
  const [open, setOpen] = useState('');
  const [fresh, setFresh] = useState({ platform: 'telegram', name: '' });
  const [msg, setMsg] = useState(null);
  const fail = e => setMsg({ text: e.message });
  // the state lines and a refused id change while a form is being filled: the editor keeps what was typed
  const load = useCallback(() => api('/api/bots/list').then(x => { setList(x.bots); setMsg(m => m?.load ? null : m); }).catch(e => setMsg({ text: e.message, load: true })), []);
  useEffect(() => {
    if (!active) return;
    load();
    const t = setInterval(load, 4000);
    return () => clearInterval(t);
  }, [active, load]);
  if (!list) return <Card title={tx('AGENT_TAB_BOTS')} id="bots">{msg ? <Msg msg={msg} /> : <p className="hint">{tx('DOWNLOADING')}</p>}</Card>;

  const add = e => {
    e.preventDefault();
    api('/api/bots/list', { body: fresh }).then(x => { setList(l => [...l, x]); setOpen(x.bot.id); setFresh(f => ({ ...f, name: '' })); setMsg(null); }).catch(fail);
  };
  const shown = list.find(b => b.bot.id === open) || list[0];
  const state = b => !b.bot.enabled ? tx('OFF') : !b.hasToken ? tx('NO_TOKEN_YET') : fromServer(b.stateCode, b.stateArgs, b.state) || tx('STARTING');
  return <Card title={tx('AGENT_TAB_BOTS')} id="bots">
    <p className="hint">{tx('RUNS_ONLY_WHILE_APP_OPEN_ONLY')}</p>
    {list.length === 0 ? <p className="hint">{tx('NO_BOT_YET_ADD_ONE_BELOW')}</p>
      : <div className="checks" id="bot-list" role="group" aria-label={tx('LIST')}>{list.map(b => <button type="button" key={b.bot.id} className={'pick' + (b === shown ? ' on' : '')} aria-pressed={b === shown}
        onClick={() => setOpen(b.bot.id)}><b translate="no">{b.bot.name}</b> · {b.bot.platform === 'discord' ? 'Discord' : 'Telegram'} · {state(b)}</button>)}</div>}
    <form className="pathrow" style={{ marginTop: 10 }} onSubmit={add}>
      <Select id="bot-new-platform" aria-label={tx('PLATFORM')} value={fresh.platform} onChange={v => setFresh({ ...fresh, platform: v })} options={PLATFORMS} />
      <input id="bot-new-name" type="text" aria-label={tx('BOT_NAME')} placeholder={tx('BOT_NAME')} maxLength="40" value={fresh.name} onChange={e => setFresh({ ...fresh, name: e.target.value })} />
      <button className="pick" id="bot-add">{tx('ADD_BOT')}</button>
    </form>
    <Msg msg={msg} />
    {shown && <BotEditor key={shown.bot.id} d={shown} agents={agents}
      onChange={x => setList(l => l.map(b => b.bot.id === x.bot.id ? x : b))}
      onGone={() => { setList(l => l.filter(b => b.bot.id !== shown.bot.id)); setOpen(''); }} />}
  </Card>;
}

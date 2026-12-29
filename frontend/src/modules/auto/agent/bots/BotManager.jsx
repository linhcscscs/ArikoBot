/* Telegram only. A manager bot (allowed in BotFather) opens Telegram's own screen for making a bot; the new one arrives in this list by itself.
   A bot made that way can have its token replaced. Deleting the Telegram account itself is done in BotFather: the Bot API offers no way. */
import { tx } from '../../../../i18n/core.js';
import { useState } from 'react';
import { api } from '../../../../lib/api.js';
import { Check } from '../../../../components/ui.jsx';

export default function BotManager({ f, set, d, info, onChange, setMsg, fail }) {
  const [want, setWant] = useState({ name: '', username: '' });
  const [link, setLink] = useState(null);
  const create = e => {
    e.preventDefault();
    api(`/api/bots/${f.id}/newbot`, { body: want }).then(x => { setLink(x); setMsg(null); }).catch(fail);
  };
  const replace = () => confirm(tx('BOT_REPLACE_TOKEN_CONFIRM', f.name)) && api(`/api/bots/${f.id}/replace-token`, { body: {} })
    .then(x => { onChange(x); setMsg({ ok: true, text: tx('BOT_TOKEN_REPLACED') }); }).catch(fail);
  return <div id="bot-manager">
    {d.bot.managedBy ? <>
      <p className="hint">{tx('BOT_MADE_BY_MANAGER')}</p>
      <button type="button" className="pick" id="bot-replace-token" onClick={replace}>{tx('BOT_REPLACE_TOKEN')}</button>
    </> : <>
      <Check checked={!!f.manager} onChange={set('manager')}>{tx('BOT_IS_MANAGER')}</Check>
      <p className="hint">{tx('BOT_MANAGER_HOW', <b>@BotFather</b>)}</p>
      {info && info.canManage === false && f.manager && <div className="res err" role="alert">{tx('BOT_TELEGRAM_SAYS_NOT_MANAGER')}</div>}
      {d.bot.manager && <form className="pathrow" style={{ marginTop: 10 }} onSubmit={create}>
        <input id="bot-new-tg-name" type="text" aria-label={tx('BOT_NAME')} placeholder={tx('BOT_NAME')} maxLength="64" value={want.name} onChange={e => setWant({ ...want, name: e.target.value })} />
        <input id="bot-new-tg-username" type="text" aria-label={tx('BOT_USERNAME_OPTIONAL')} placeholder={tx('BOT_USERNAME_OPTIONAL')} maxLength="32" value={want.username} onChange={e => setWant({ ...want, username: e.target.value })} />
        <button className="pick" id="bot-create-tg">{tx('BOT_CREATE_TELEGRAM_BOT')}</button>
      </form>}
      {link && <p className="hint" id="bot-newbot-link">{tx('BOT_OPEN_LINK_IN_TELEGRAM', link.minutes)} <a className="bot-link" href={link.link} target="_blank" rel="noopener noreferrer">{link.link}</a></p>}
    </>}
    <p className="hint">{tx('BOT_DELETE_ACCOUNT_IN_BOTFATHER')}</p>
  </div>;
}

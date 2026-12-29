/* Who may talk to this bot: the admin id, the ids allowed one by one, and for Discord a search by name. */
import { tx, named } from '../../../../i18n/core.js';
import { useState } from 'react';
import { api } from '../../../../lib/api.js';
import { Select } from '../../../../components/ui.jsx';
import Rights from './Rights.jsx';

export default function BotPeople({ f, d, info, agent, setAdmin, typeAdmin, saveUsers, fail }) {
  const [who, setWho] = useState({ id: '', name: '' });
  const [find, setFind] = useState({ guild: '', query: '', found: null });
  const users = d.bot.users || [], label = f.platform === 'discord' ? 'Discord' : 'Telegram';
  // edits of the list the app has when they are saved (BotEditor saveUsers), not of the one shown
  const add = one => saveUsers(list => list.some(u => u.id === one.id) ? list.map(u => u.id === one.id ? one : u) : [...list, { platform: f.platform, ...one }]);
  const guilds = [...new Map([...(info?.guilds || []).map(g => [g.id, g.name]), ...(f.channels || []).filter(c => c.guildId).map(c => [c.guildId, c.guildName || c.guildId])])];
  const guild = find.guild || guilds[0]?.[0] || '';
  const search = e => {
    e.preventDefault();
    api(`/api/bots/${f.id}/members?guild=${guild}&query=${encodeURIComponent(find.query)}`).then(found => setFind(o => ({ ...o, found }))).catch(fail);
  };
  const stranger = d.stranger && d.stranger !== f.admin && !users.some(u => u.id === d.stranger) ? d.stranger : '';

  return <>
    <label className="f" htmlFor="bot-admin">ID Admin {label}</label>
    <input id="bot-admin" type="text" inputMode="numeric" placeholder={tx('YOUR_ID_DIGITS')} value={f.admin || ''} onChange={e => typeAdmin(e.target.value)} />
    {stranger && <div className="pathrow">
      {!f.admin && <button type="button" className="pick" onClick={() => setAdmin(stranger)}>{tx('ID_ME_SET_AS_ADMIN', stranger)}</button>}
      <button type="button" className="pick" onClick={() => confirm(tx('ALLOW_ID_CHAT_AGENT_ONLY_AGREE', stranger)) && add({ id: stranger, name: '' })}>{tx('ALLOW_ID_ON', stranger, label)}</button></div>}
    <p className="hint">{tx('ONLY_ADMIN_IDS_ABOVE_HAVE_AGENTS')} {tx('ANYONE_CAN_SEND_ID_TO_GET_THEIR_ID', <code>!id</code>)}</p>
    {users.length === 0 ? <p className="hint">{tx('NO_ONE_YET')}</p>
      : <table className="lt" id="bot-users"><thead><tr><th>ID</th><th>{tx('FRIENDLY_NAME')}</th><th>{tx('EXTRA_PERMISSIONS')}</th><th></th></tr></thead>
        <tbody>{users.map(u => <tr key={u.id}><td>{u.id}</td><td translate="no">{u.name}</td>
          <td><Rights who={u.name || u.id} value={u} agent={agent} onChange={patch => add({ ...u, ...patch })} /></td>
          <td className="act"><button type="button" className="pick" onClick={() => confirm(tx('REVOKE_PERMISSIONS_OF', u.name || u.id)) && saveUsers(list => list.filter(x => x.id !== u.id))}>{tx('DELETE')}</button></td></tr>)}</tbody></table>}
    <form className="pathrow" style={{ marginTop: 10 }} onSubmit={e => { e.preventDefault(); add({ id: who.id.trim(), name: who.name }).then(ok => ok && setWho({ id: '', name: '' })); }}>
      <input id="bot-who-id" type="text" inputMode="numeric" aria-label="ID" placeholder={tx('ID_DIGITS')} value={who.id} onChange={e => setWho({ ...who, id: e.target.value })} />
      <input id="bot-who-name" type="text" aria-label={tx('FRIENDLY_NAME')} placeholder={tx('FRIENDLY_NAME')} maxLength="40" value={who.name} onChange={e => setWho({ ...who, name: e.target.value })} />
      <button className="pick" id="bot-who-add" disabled={!who.id.trim()}>{tx('ADD')}</button>
    </form>
    {f.platform === 'discord' && guilds.length > 0 && d.hasToken && <form className="pathrow" style={{ marginTop: 10 }} onSubmit={search}>
      {guilds.length > 1 && <Select aria-label="Server" value={guild} onChange={v => setFind({ ...find, guild: v, found: null })} options={guilds} />}
      <input id="bot-find" type="text" aria-label={tx('FIND_SERVER_MEMBER_BY_NAME')} placeholder={tx('FIND_SERVER_MEMBER_BY_NAME')} maxLength="32" value={find.query} onChange={e => setFind({ ...find, query: e.target.value })} />
      <button className="pick" id="bot-find-go" disabled={!find.query.trim()}>{tx('FIND')}</button>
    </form>}
    {find.found && (find.found.length === 0 ? <p className="hint">{tx('NO_ONE_BY_THAT_NAME')}</p>
      : <div className="checks" id="bot-found">{find.found.map(m => <button type="button" className="pick" key={m.id} onClick={() => add({ id: m.id, name: m.name.slice(0, 40) })}>{named(tx('ADD'), <span translate="no">{m.name}</span>)}</button>)}</div>)}
  </>;
}

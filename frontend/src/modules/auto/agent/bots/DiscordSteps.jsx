/* Discord, after the token: what is wrong in plain words, then the channels (one tab) and the roles (another) picked by name, never by id. */
import { tx, named } from '../../../../i18n/core.js';
import { Select } from '../../../../components/ui.jsx';
import Rights from './Rights.jsx';

/* the servers the check found, with what is saved but was not found (no check yet, or the bot lost sight of it) */
function servers(info, f) {
  const all = (info?.guilds || []).map(g => ({ ...g, channels: [...g.channels], roles: [...g.roles] }));
  const of = x => all.find(g => g.id === x.guildId) || all[all.push({ id: x.guildId, name: x.guildName || x.guildId || tx('SAVED_EARLIER'), channels: [], roles: [] }) - 1];
  for (const c of f.channels || []) { const g = of(c); if (!g.channels.some(x => x.id === c.id)) g.channels.push({ id: c.id, name: c.name || c.id }); }
  for (const r of f.roles || []) { const g = of(r); if (!g.roles.some(x => x.id === r.id)) g.roles.push({ id: r.id, name: r.name || r.id }); }
  return all;
}

export function DiscordChannels({ f, setF, info, test }) {
  const channels = f.channels || [], all = servers(info, f);
  const channel = (g, c, patch) => {
    const next = { id: c.id, name: c.name, guildId: g.id, guildName: g.name, push: false, pull: false, ...channels.find(x => x.id === c.id), ...patch };
    setF(o => ({ ...o, channels: [...channels.filter(x => x.id !== c.id), ...(next.push || next.pull ? [next] : [])] }));
  };
  const tick = (g, c, k, label, off) => <input type="checkbox" aria-label={named(label, '#' + c.name)} checked={!!channels.find(x => x.id === c.id)?.[k]}
    disabled={off && !channels.find(x => x.id === c.id)?.[k]} onChange={e => channel(g, c, { [k]: e.target.checked })} />;

  return <div id="bot-discord">
    {info?.intentOff && <div className="res err" role="alert">{tx('MESSAGE_CONTENT_INTENT_OFF_SWITCH_ON', <b>discord.com/developers/applications</b>, <b>Bot</b>, <b>Message Content Intent</b>)}</div>}
    {info && info.guilds.length === 0 && <div className="res err" role="alert">{tx('BOT_IN_NO_SERVER_YET_OPEN_INVITE')}</div>}
    {info && <p className="hint"><a href={info.invite} target="_blank" rel="noopener noreferrer" id="bot-invite">{tx('OPEN_INVITE_LINK_ADD_BOT_SERVER')}</a></p>}

    <h4>{tx('CHANNELS')}</h4>
    <p className="hint"><b>{tx('STEP', 2)}</b> {tx('TICK_CHANNELS_BOT_SENDS_AND_READS')}</p>
    {all.every(g => g.channels.length === 0) && <p className="hint">{tx('CLICK_CHECK_STEP_1_SEE_CHANNELS')}</p>}
    {all.filter(g => g.channels.length > 0).map(g => <table className="lt" key={g.id} data-guild={g.id}>
      <thead><tr><th translate="no">{g.name}</th><th>{tx('GETS_NOTIFICATIONS')}</th><th>{tx('READS_AND_ANSWERS')}</th><th></th></tr></thead>
      <tbody>{g.channels.map(c => <tr key={c.id}><td translate="no">#{c.name}{c.canSend === false && <div className="hint">{tx(c.canRead === false ? 'BOT_CANNOT_SEE_THIS_CHANNEL' : 'BOT_CANNOT_WRITE_THIS_CHANNEL')}</div>}</td>
        <td>{tick(g, c, 'push', tx('GETS_NOTIFICATIONS'), c.canSend === false)}</td>
        <td>{tick(g, c, 'pull', tx('READS_AND_ANSWERS'), c.canSend === false || c.canRead === false)}</td>
        <td className="act">{test && c.canSend !== false && <button type="button" className="pick" onClick={() => test(c.id)}>{tx('SEND_TEST')}</button>}</td></tr>)}</tbody></table>)}
    {channels.length > 0 && !channels.some(c => c.pull) && <p className="hint">{tx('NO_CHANNEL_READ_BOT_ONLY_SENDS')}</p>}
  </div>;
}

export function DiscordRoles({ f, setF, info, agent }) {
  const roles = f.roles || [], all = servers(info, f);
  const role = (g, r, patch) => {
    const next = { id: r.id, name: r.name, guildId: g.id, level: 'user', ...roles.find(x => x.id === r.id), ...patch };
    setF(o => ({ ...o, roles: [...roles.filter(x => x.id !== r.id), ...(next.level ? [next] : [])] }));
  };
  return <div id="bot-roles">
    <h4>{tx('ROLES')}</h4>
    <p className="hint"><b>{tx('STEP', 3)}</b> {tx('GIVE_DISCORD_ROLES_A_LEVEL_OPTIONAL')}</p>
    {roles.some(r => r.level === 'admin') && <div className="res err" role="alert" id="bot-role-warning">{tx('WARNING_ROLE_ADMIN_ANYONE_WHO_GRANTS')}</div>}
    {all.filter(g => g.roles.length > 0).map(g => <table className="lt" key={g.id}>
      <thead><tr><th translate="no">{g.name}</th><th>{tx('LEVEL')}</th><th>{tx('EXTRA_PERMISSIONS')}</th></tr></thead>
      <tbody>{g.roles.map(r => {
        const saved = roles.find(x => x.id === r.id);
        return <tr key={r.id}><td translate="no">{r.name}</td>
          <td><Select aria-label={named(tx('LEVEL'), r.name)} style={{ minWidth: 140 }} value={saved?.level || ''} onChange={v => role(g, r, { level: v })}
            options={[['', tx('NONE')], ['user', tx('USER_LEVEL')], ['admin', 'Admin']]} /></td>
          <td>{saved?.level === 'user' && <Rights who={r.name} value={saved} agent={agent} onChange={patch => role(g, r, patch)} />}</td></tr>;
      })}</tbody></table>)}
  </div>;
}

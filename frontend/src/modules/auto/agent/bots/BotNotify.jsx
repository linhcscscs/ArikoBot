/* What the app tells through this bot, and where; then the commands people can send it. Saved with the Save button. */
import { tx } from '../../../../i18n/core.js';
import { Select } from '../../../../components/ui.jsx';

const EVENTS = [['job_done', 'BOT_EVENT_JOB_DONE_LABEL'], ['job_failed', 'BOT_EVENT_JOB_FAILED_LABEL'], ['post_done', 'BOT_EVENT_POST_DONE_LABEL'], ['post_failed', 'BOT_EVENT_POST_FAILED_LABEL']];

/* where this bot may write on its own: its push channels (Discord), its admin or the people it allows (Telegram) */
function places(f) {
  if (f.platform === 'discord') return (f.channels || []).filter(c => c.push).map(c => [c.id, '#' + (c.name || c.id)]);
  return [...(f.admin ? [[f.admin, `Admin (${f.admin})`]] : []), ...(f.users || []).filter(u => u.id !== f.admin).map(u => [u.id, u.name ? `${u.name} (${u.id})` : u.id])];
}

export default function BotNotify({ f, set }) {
  const events = f.events || [], to = places(f);
  const pick = (event, where) => set('events')([...events.filter(e => e.event !== event), ...(where ? [{ event, to: where }] : [])]);
  return <div id="bot-notify">
    <h4>{tx('BOT_NOTICES')}</h4>
    <p className="hint">{tx(f.platform === 'discord' ? 'BOT_NOTICES_GO_TO_DISCORD' : 'BOT_NOTICES_GO_TO_TELEGRAM')}</p>
    {to.length === 0 ? <p className="hint" id="bot-notify-none">{tx(f.platform === 'discord' ? 'BOT_NO_PUSH_CHANNEL_YET' : 'BOT_NO_ADMIN_YET')}</p>
      : <table className="lt" id="bot-events"><thead><tr><th>{tx('BOT_WHEN_THIS_HAPPENS')}</th><th>{tx('BOT_TELL')}</th></tr></thead>
        <tbody>{EVENTS.map(([k, label]) => {
          const now = events.find(e => e.event === k)?.to || '';
          return <tr key={k}><td>{tx(label)}</td>
            <td><Select aria-label={tx(label)} data-event={k} style={{ minWidth: 200 }} value={now} onChange={v => pick(k, v)}
              options={[['', tx('OFF')], ...to, ...(now && !to.some(x => x[0] === now) ? [[now, now]] : [])]} /></td></tr>;
        })}</tbody></table>}
    <p className="hint">{tx('BOT_NOTICES_SHORT_NO_PATHS')}</p>

    <h4>{tx('BOT_COMMANDS')}</h4>
    <table className="lt" id="bot-commands"><tbody>
      <tr><td><code>!help</code></td><td>{tx('BOT_CMD_HELP')}</td></tr>
      <tr><td><code>!id</code></td><td>{tx('BOT_CMD_ID')}</td></tr>
      <tr><td><code>!status</code></td><td>{tx('BOT_CMD_STATUS')}</td></tr>
      <tr><td><code>!jobs</code></td><td>{tx('BOT_CMD_JOBS')}</td></tr>
      <tr><td><code>!stop &lt;id&gt;</code></td><td>{tx('BOT_CMD_STOP')}</td></tr>
      <tr><td><code>!run &lt;workflow&gt;</code></td><td>{tx('BOT_CMD_RUN')}</td></tr>
      <tr><td><code>!retry &lt;id&gt;</code></td><td>{tx('BOT_CMD_RETRY')}</td></tr>
    </tbody></table>
    <p className="hint">{tx('BOT_ADMIN_COMMANDS_SAME_LIMITS')}</p>
  </div>;
}

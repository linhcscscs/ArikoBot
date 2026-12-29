/* The bot's command log: who sent which command and what came of it, newest first. Chat itself is never written down. */
import { tx } from '../../../../i18n/core.js';
import { useCallback, useEffect, useState } from 'react';
import { api } from '../../../../lib/api.js';

const LEVEL = { admin: () => 'Admin', user: () => tx('USER_LEVEL'), stranger: () => tx('BOT_STRANGER') };
const RESULT = { ok: 'BOT_RESULT_OK', refused: 'BOT_RESULT_REFUSED', failed: 'BOT_RESULT_FAILED', unknown: 'BOT_RESULT_UNKNOWN' };

export default function BotLog({ id }) {
  const [rows, setRows] = useState(null);
  const [error, setError] = useState('');
  const load = useCallback(() => api(`/api/bots/${id}/log`).then(x => { setRows(x); setError(''); }).catch(e => setError(e.message)), [id]);
  useEffect(() => { load(); }, [load]);
  return <div id="bot-log">
    <h4>{tx('BOT_COMMAND_LOG')}</h4>
    <p className="hint">{tx('BOT_LOG_ONLY_COMMANDS', 500)} <button type="button" className="pick" id="bot-log-reload" onClick={load}>{tx('BOT_RELOAD')}</button></p>
    {error && <div className="res err" role="alert">{error}</div>}
    {rows && (rows.length === 0 ? <p className="hint">{tx('NOTHING_YET')}</p>
      : <table className="lt bot-log"><thead><tr><th>{tx('BOT_AT')}</th><th>{tx('BOT_WHO')}</th><th>{tx('LEVEL')}</th><th>{tx('BOT_COMMAND')}</th><th>{tx('RESULT')}</th></tr></thead>
        <tbody>{rows.map((r, i) => <tr key={i}>
          <td className="when">{new Date(r.at).toLocaleString(document.documentElement.lang || 'vi')}</td>
          <td><span translate="no">{r.name}</span>{r.name && ' · '}<span className="hint">{r.who}</span></td>
          <td>{(LEVEL[r.level] || (() => r.level))()}</td>
          <td className="what" translate="no">{r.what || <span className="hint">{tx('BOT_A_MESSAGE_NOT_KEPT')}</span>}</td>
          <td>{RESULT[r.result] ? tx(RESULT[r.result]) : r.result}</td></tr>)}</tbody></table>)}
  </div>;
}

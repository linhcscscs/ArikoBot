/* How the app keeps one account signed in (server: SocialSessions.cs), with "Refresh now". Never shows a token. */
import { tx } from '../../../i18n/core.js';

const days = t => Math.max(0, Math.ceil((new Date(t) - Date.now()) / 864e5));
const when = t => new Date(t).toLocaleString(document.documentElement.lang || 'vi'); // as the page's language writes it, not the browser's

export default function Session({ s, busy, onRefresh }) {
  if (!s) return null;
  const last = s.refreshedAt || s.checkedAt;
  const kept = [tx('SESSION_KEPT'), s.mode === 'check' && tx('SESSION_PAGE_TOKEN_NO_EXPIRY'), s.expiresAt && tx('SESSION_RENEWS_IN_DAYS', days(s.expiresAt))].filter(Boolean).join(' · ');
  return <div className="hint">
    {s.reconnect ? <p className="warn">{tx('SESSION_NEEDS_RECONNECT', s.reconnect)}</p>
      : s.hardExpiresAt ? <p className="warn">{tx('SESSION_HARD_EXPIRES_IN_DAYS', days(s.hardExpiresAt))}</p>
        : <p className="ok">{kept}</p>}
    {last && <p>{tx('SESSION_LAST_OK', when(last))}</p>}
    {s.retryAt && new Date(s.retryAt) > Date.now() && <p className="warn">{tx('SESSION_RETRY_AT', when(s.retryAt))}</p>}
    <button type="button" className="pick" disabled={busy} onClick={onRefresh}>{tx('REFRESH_NOW')}</button>
  </div>;
}

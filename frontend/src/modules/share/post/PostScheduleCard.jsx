/* Scheduled posts table with filter toolbar, retry/comment/delete actions, and cross-machine warning. */
import { tx, fromServer, named, listed } from '../../../i18n/core.js';
import { api } from '../../../lib/api.js';
import { Button, Card, DataTable, Empty, ErrorBanner, StatusBadge, Toolbar } from '../../../components/ui.jsx';
import { PLATFORMS } from '../social.js';
import { when } from '../../../lib/format.js';
import { STATUS, TONE, UNSURE } from './postHelpers.js';

export default function PostScheduleCard({ others, loadErr, loadPosts, posts, find, drawn, more, setBox, act, go }) {
  const cols = [
    { key: 'time', title: tx('POST_TIME') },
    { key: 'dest', title: tx('POSTING_DESTINATION') },
    { key: 'title', title: tx('TITLE') },
    { key: 'status', title: tx('STATUS') },
    { key: 'act', title: '' },
  ];

  return <Card title={tx('POSTING_SCHEDULE')}>
    {others.length > 0 && <p className="warn" role="alert" id="po-machines">{tx('OTHER_MACHINE_SAME_DATA', listed(others))}</p>}
    <ErrorBanner error={loadErr} onRetry={loadPosts} />
    <Toolbar left={posts.length > 0 && find} right={<Button size="sm" id="po-add-existing" onClick={() => setBox({})}>{tx('ADD_EXISTING_POST')}</Button>} />
    <DataTable className="tbl lt" label={tx('POSTING_SCHEDULE')} columns={cols} rows={drawn} empty={<Empty>{tx('NO_POSTS_YET')}</Empty>}
      renderRow={p => {
        const retry = p.status === 'error' || p.status === 'missed' || (p.status === 'done' && p.commentStatus === 'error');
        const err = fromServer(p.errorCode, p.errorArgs, p.error);
        return <tr key={p.id} id={'po-row-' + p.id} tabIndex={-1}>
          <td>{when(p.publishAt)}</td>
          <td>{PLATFORMS[p.platform] || p.platform}</td>
          <td translate="no">
            {p.title}{p.link && <>{p.title && ' '}<a href={p.link} target="_blank" rel="noopener noreferrer" style={{ color: 'var(--accent)' }}>{tx('OPEN_POST')}</a></>}
            {p.remoteId && <><br /><span className="hint">ID {p.remoteId}</span></>}
          </td>
          <td>
            <StatusBadge tone={TONE[p.status] || 'neutral'}>{STATUS[p.status] || p.status}</StatusBadge>
            {p.added && ' · ' + tx('ADDED_BY_LINK')}
            {p.commentStatus === 'done' && ' ' + tx('COMMENTED')}
            {err && <><br /><span className="warn">{err}</span></>}
            {p.sessionRisk && <><br /><span className="warn">{tx(p.sessionRisk === 'reconnect' ? 'SESSION_RISK_RECONNECT' : 'SESSION_RISK_EXPIRES')}</span> <Button size="sm" className="po-reconnect" onClick={() => go('connect')}>{tx('CONNECT_ACCOUNT')}</Button></>}
          </td>
          <td className="act">
            {p.status === 'done' && p.remoteId && <><Button size="sm" onClick={() => setBox(p)}>{tx('COMMENT')}</Button>{' '}</>}
            {retry && <Button size="sm" onClick={() => {
              const unsure = p.status !== 'missed' && UNSURE.includes(p.errorCode);
              const ask = p.status === 'done' ? tx('RESEND_COMMENT') : tx('POST_RIGHT_NOW');
              act(unsure ? `${err}\n\n${named(PLATFORMS[p.platform] || p.platform, p.title)}${p.link ? '\n' + p.link : ''}\n\n${ask}` : tx('POST_RIGHT_NOW'),
                () => api(`/api/social/posts/${p.id}/retry${unsure ? `?sure=true&seen=${p.tries ?? 0}` : ''}`, { body: {} }));
            }}>{p.status === 'done' ? tx('RESEND_COMMENT') : tx('POST_NOW')}</Button>}{' '}
            <Button size="sm" variant="danger" onClick={() => act(tx('REMOVE_FROM_LIST_VIDEOS_ALREADY_POSTED'), () => api('/api/social/posts/' + p.id, { method: 'DELETE' }))}>{tx('DELETE')}</Button>
          </td>
        </tr>;
      }} />
    {more}
  </Card>;
}

/* Numbers of the posts this app published (server: SocialStats.cs), and the posting hours that did best on this machine. */
import { tx, fromServer } from '../../i18n/core.js';
import { useEffect, useMemo, useState } from 'react';
import { useAsyncList } from '../../hooks/useAsyncList.js';
import { api } from '../../lib/api.js';
import { Button, Card, Check, Empty, ErrorBanner, Field, Hint, Msg, Select, StatusBadge, Text, Toolbar, Wide } from '../../components/ui.jsx';
import { PLATFORMS } from './social.js';
import { when, numText } from '../../lib/format.js';

const FIELDS = ['views', 'likes', 'comments', 'shares'];
const DAYS = () => [tx('STATS_SUN'), tx('STATS_MON'), tx('STATS_TUE'), tx('STATS_WED'), tx('STATS_THU'), tx('STATS_FRI'), tx('STATS_SAT')];
const HEAD = { background: 'none', border: 0, padding: 0, color: 'inherit', font: 'inherit', cursor: 'pointer' };

/* the last reading, and how much the views grew since the reading at least 24 h before it */
function summary(p) {
  const last = p.snaps.at(-1) || null;
  const before = last && [...p.snaps].reverse().find(s => new Date(last.t) - new Date(s.t) >= 864e5);
  return { last, d24: before && last.views != null && before.views != null ? last.views - before.views : null };
}

/* views over time, drawn in a small box; nothing to draw below two readings */
function Sparkline({ snaps }) {
  const pts = snaps.filter(s => s.views != null).map(s => [new Date(s.t).getTime(), s.views]);
  if (pts.length < 2) return null;
  const [w, h] = [80, 20], xs = pts.map(p => p[0]), ys = pts.map(p => p[1]);
  const x0 = Math.min(...xs), dx = Math.max(...xs) - x0 || 1, y0 = Math.min(...ys), dy = Math.max(...ys) - y0 || 1;
  const line = pts.map(([x, y]) => `${((x - x0) / dx * w).toFixed(1)},${(h - (y - y0) / dy * (h - 2) - 1).toFixed(1)}`).join(' ');
  return <svg width={w} height={h} viewBox={`0 0 ${w} ${h}`} aria-hidden="true"><polyline points={line} fill="none" stroke="var(--accent)" strokeWidth="1.5" /></svg>;
}

export default function StatsPage({ active }) {
  const { items: data, error: loadErr, reload: load } = useAsyncList('/api/social/stats', { active });
  const [msg, setMsg] = useState(null);
  const [busy, setBusy] = useState(false);
  const [f, setF] = useState({ platform: '', from: '', to: '' });
  const [sort, setSort] = useState({ key: 'publishAt', dir: -1 });

  useEffect(() => { // the numbers of a page left open grow on their own
    if (!active) return;
    const timer = setInterval(load, 30000);
    return () => clearInterval(timer);
  }, [active, load]);

  const refresh = async () => {
    setBusy(true);
    try { const r = await api('/api/social/stats/refresh', { body: {} }); setMsg({ ok: true, text: tx('STATS_UPDATED', r.read) }); }
    catch (e) { setMsg({ text: e.message }); }
    setBusy(false); load();
  };
  const toggle = async on => {
    try { await api('/api/social/stats/settings', { body: { enabled: on } }); load(); } catch (e) { setMsg({ text: e.message }); }
  };

  const rows = useMemo(() => {
    if (!data) return [];
    const from = f.from ? new Date(f.from + 'T00:00') : null, to = f.to ? new Date(f.to + 'T23:59:59') : null;
    const list = data.posts.filter(p => (!f.platform || p.platform === f.platform) && (!from || new Date(p.publishAt) >= from) && (!to || new Date(p.publishAt) <= to))
      .map(p => ({ ...p, name: p.title || (p.description || '').split('\n')[0], ...summary(p) }));
    const val = r => sort.key === 'd24' ? r.d24 : FIELDS.includes(sort.key) ? r.last?.[sort.key] : sort.key === 'publishAt' ? new Date(r.publishAt).getTime() : String(r[sort.key] || '').toLowerCase();
    return list.sort((a, b) => { const x = val(a), y = val(b); return x == null ? 1 : y == null ? -1 : (x > y ? 1 : x < y ? -1 : 0) * sort.dir; });
  }, [data, f, sort]);

  const total = k => { const v = rows.map(r => k === 'd24' ? r.d24 : r.last?.[k]).filter(x => x != null); return v.length ? v.reduce((a, b) => a + b, 0) : null; };
  const head = (key, label, align) => <th style={align ? { textAlign: align } : undefined} aria-sort={sort.key === key ? (sort.dir > 0 ? 'ascending' : 'descending') : undefined}><button type="button" style={HEAD} onClick={() => setSort(s => ({ key, dir: s.key === key ? -s.dir : -1 }))}>{label}{sort.key === key ? (sort.dir > 0 ? ' ▲' : ' ▼') : ''}</button></th>;
  const best = data?.best?.[f.platform || 'all'];
  const days = DAYS();

  return <>
    <Card title={tx('POST_STATS')}>
      <Hint>{tx('STATS_UNTESTED_NOTE')}</Hint>
      <ErrorBanner error={loadErr} onRetry={load} />
      {data && <>
        <Check checked={data.enabled} onChange={toggle} id="st-auto">{tx('STATS_AUTO_READ', data.everyHours, data.days)}</Check>
        {!data.enabled && <Hint>{tx('STATS_OFF')}</Hint>}
        {!data.connected.length && <Hint>{tx('STATS_NO_PLATFORM_CONNECTED')}</Hint>}
        {Object.entries(data.paused || {}).map(([p, until]) => <p key={p}><StatusBadge tone="warn">{tx('STATS_PAUSED', PLATFORMS[p] || p, when(until))}</StatusBadge></p>)}
      </>}
      <Toolbar style={{ marginTop: 10 }} left={<Button variant="primary" id="st-refresh" busy={busy} disabled={!data?.enabled || !data?.connected.length} onClick={refresh}>{busy ? tx('STATS_UPDATING') : tx('STATS_UPDATE_NOW')}</Button>} />
      <Msg msg={msg} />
      <div className="grid" style={{ marginTop: 12 }}>
        <Field label={tx('POSTING_DESTINATION')}><Select id="st-platform" value={f.platform} onChange={v => setF(o => ({ ...o, platform: v }))} options={[['', tx('STATS_ALL_PLATFORMS')], ...Object.entries(PLATFORMS)]} /></Field>
        <Field label={tx('STATS_FROM')}><Text id="st-from" type="date" value={f.from} onChange={v => setF(o => ({ ...o, from: v }))} /></Field>
        <Field label={tx('STATS_TO')}><Text id="st-to" type="date" value={f.to} onChange={v => setF(o => ({ ...o, to: v }))} /></Field>
      </div>
      {!data && !loadErr ? <p className="hint" role="status">{tx('LOADING')}</p>
        : rows.length ? <Wide style={{ marginTop: 12 }} label={tx('POST_STATS')}><table className="tbl lt" id="st-table"><thead>
        <tr>{head('platform', tx('POSTING_DESTINATION'))}{head('name', tx('TITLE'))}{head('publishAt', tx('POST_TIME'))}{head('views', tx('STATS_VIEWS'), 'right')}{head('likes', tx('STATS_LIKES'), 'right')}
          {head('comments', tx('STATS_COMMENTS'), 'right')}{head('shares', tx('STATS_SHARES'), 'right')}{head('d24', tx('STATS_CHANGE_24H'), 'right')}<th>{tx('STATS_TREND')}</th></tr>
      </thead><tbody>
        {rows.map(r => { const err = fromServer(r.errorCode, r.errorArgs, r.error); return <tr key={r.id}>
          <td>{PLATFORMS[r.platform] || r.platform}</td>
          <td translate="no">{r.link ? <a translate="no" href={r.link} target="_blank" rel="noopener noreferrer" style={{ color: 'var(--accent)' }}>{r.name || r.id}</a> : (r.name || r.id)}
            {!r.last && !err && <><br /><span className="hint">{tx('STATS_NOT_READ_YET')}</span></>}
            {r.missing && <><br /><span className="hint">{tx('STATS_PARTIAL', r.missing)}</span></>}
            {err && <><br /><span className="warn">{err}</span></>}</td>
          <td>{when(r.publishAt)}</td>
          {FIELDS.map(k => <td key={k} style={{ textAlign: 'right' }}>{numText(r.last?.[k])}</td>)}
          <td style={{ textAlign: 'right' }}>{r.d24 == null ? '—' : (r.d24 >= 0 ? '+' : '') + numText(r.d24)}</td>
          <td><Sparkline snaps={r.snaps} /></td></tr>; })}
      </tbody><tfoot>
        <tr><td colSpan="3"><b>{tx('STATS_TOTAL')}</b></td>{FIELDS.map(k => <td key={k} style={{ textAlign: 'right' }}><b>{numText(total(k))}</b></td>)}<td style={{ textAlign: 'right' }}><b>{numText(total('d24'))}</b></td><td /></tr>
      </tfoot></table></Wide> : data && <Empty>{tx('STATS_NO_POSTS')}</Empty>}
    </Card>
    <Card title={tx('STATS_BEST_HOURS')}>
      {data && <Hint>{tx('STATS_BEST_HOURS_HINT', data.minPerSlot, data.minPosts)}</Hint>}
      {best && (best.posts < data.minPosts ? <p id="st-best-none">{tx('STATS_NOT_ENOUGH_DATA', best.posts, data.minPosts)}</p>
        : best.slots.length ? <ol id="st-best">{best.slots.map(s => <li key={s.weekday + '-' + s.hour}>{tx('STATS_SLOT', days[s.weekday], String(s.hour).padStart(2, '0'), numText(s.avg), s.n)}</li>)}</ol>
          : <p>{tx('STATS_NO_SLOT', data.minPerSlot)}</p>)}
    </Card>
    <Card title={tx('STATS_WHAT_EACH_PLATFORM_GIVES')}>
      <ul className="hint">
        <li>{tx('STATS_HELP_YOUTUBE')}</li>
        <li>{tx('STATS_HELP_FACEBOOK', 'pages_read_engagement', 'read_insights')}</li>
        <li>{tx('STATS_HELP_INSTAGRAM', 'instagram_basic', 'instagram_manage_insights')}</li>
        <li>{tx('STATS_HELP_THREADS', 'threads_manage_insights')}</li>
        <li>{tx('STATS_TIKTOK_NOT_POSTED')}</li>
        <li>{tx('STATS_NO_API_PLATFORM', 'Shopee Video')}</li>
      </ul>
    </Card>
  </>;
}

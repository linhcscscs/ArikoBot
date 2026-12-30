/* Lịch nội dung: the posts of every connected account on a month or week grid.
   Times are in the machine's zone. Moving a post uses POST /api/calendar/posts/{id}/move; only a scheduled post can move. */
import { tx, glue, named, listed } from '../../i18n/core.js';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { useAsyncList } from '../../hooks/useAsyncList.js';
import { Button, Card, Empty, ErrorBanner, Msg, Select, StatusBadge, Text, Toolbar } from '../../components/ui.jsx';
import { I, Icon } from '../../shell/Icon.jsx';
import { addDays, atDay, clashes, dayKey, gaps, groupByDay, monthGrid, sameDay, toInput, usualPlatforms, weekDays, DAY } from '../../lib/calendar.js';
import { PLATFORMS, postCoded, useOtherMachines } from './social.js';
import { lang, when } from '../../lib/format.js';
import ExcelBar from '../../components/ExcelBar.jsx';
import './calendar.css';

const MARK = { youtube: 'YT', facebook: 'FB', instagram: 'IG', threads: 'TH' };
const ICON_PATH = { scheduled: I.info, uploading: I.upload, done: I.check, error: I.close, missed: I.alert };
const TONE = { scheduled: 'run', uploading: 'run', done: 'ok', error: 'err', missed: 'warn' };
const STATE = () => ({ scheduled: tx('SCHEDULED_2'), uploading: tx('POSTING'), done: tx('POSTED'), error: tx('ERROR_2'), missed: tx('OVERDUE_APP_WAS_OFF') });
const hhmm = p => new Date(p.publishAt).toLocaleTimeString(lang(), { hour: '2-digit', minute: '2-digit' });
// a post in a button's name: two buttons of the day's list say which post they act on
const about = p => `${hhmm(p)} ${PLATFORMS[p.platform] || p.platform} ${p.title || ''}`.trim();
const riskText = p => p.sessionRisk ? tx(p.sessionRisk === 'reconnect' ? 'SESSION_RISK_RECONNECT' : 'SESSION_RISK_EXPIRES') : '';
const EMPTY = []; // the same empty list every render, so the memos below do not start over

export default function CalendarPage({ active }) {
  const { go, patchDraft } = useApp();
  const today = new Date();
  const [view, setView] = useState('month');
  const [cursor, setCursor] = useState(today);
  const [focus, setFocus] = useState(today);
  const [picked, setPicked] = useState(null); // the day whose list is open
  const [fPlat, setFPlat] = useState('');
  const [fState, setFState] = useState('');
  const [editing, setEditing] = useState(null); // { id, value }
  const [over, setOver] = useState('');
  const [msg, setMsg] = useState(null);
  const byKey = useRef(false); // focus moved by the keyboard: put the real focus there after the render
  const grid = useRef(null);
  const edited = useRef(''); // the post whose time was being edited: the focus goes back to its button
  const others = useOtherMachines(active);

  const days = useMemo(() => view === 'month' ? monthGrid(cursor.getFullYear(), cursor.getMonth()) : weekDays(cursor), [view, cursor]);
  const first = +days[0], last = +addDays(days.at(-1), 1);
  // the 30 days before today feed the "usually posts" rule, also on a past month; the day in its keys moves that window when a page is open across midnight
  const range = useMemo(() => {
    const now = Date.now(), from = Math.min(first, now - 30 * DAY), to = Math.max(last, now);
    return `/api/calendar/posts?from=${encodeURIComponent(new Date(from).toISOString())}&to=${encodeURIComponent(new Date(to).toISOString())}`;
  }, [first, last, dayKey(today)]);
  const { items: shownPosts, error: loadErr, reload: load } = useAsyncList(range, { active });
  const posts = shownPosts || EMPTY;
  useEffect(() => { // a grid left open follows a post made or moved elsewhere
    if (!active) return;
    const t = setInterval(load, 10000);
    return () => clearInterval(t);
  }, [active, load]);
  useEffect(() => { if (byKey.current) { byKey.current = false; grid.current?.querySelector(`[data-day="${dayKey(focus)}"]`)?.focus(); } }, [focus, days]);
  useEffect(() => {
    if (editing) edited.current = editing.id;
    else if (edited.current) { (document.getElementById('cal-edit-' + edited.current) || document.getElementById('cal-add'))?.focus(); edited.current = ''; }
  }, [editing]);

  const shown = useMemo(() => posts.filter(p => (!fPlat || p.platform === fPlat) && (!fState || p.status === fState)), [posts, fPlat, fState]);
  const perDay = useMemo(() => groupByDay(shown), [shown]);
  const states = STATE();

  /* notes: computed here from the posts, never blocking */
  const notes = useMemo(() => {
    const own = posts.filter(p => !fPlat || p.platform === fPlat);
    const inRange = view === 'month' ? days.filter(d => d.getMonth() === cursor.getMonth()) : days;
    const short = k => { const d = new Date(k + 'T00:00'); return d.toLocaleDateString(lang(), { day: 'numeric', month: 'numeric' }); };
    const gapLines = Object.entries(Object.groupBy(gaps(own, inRange, usualPlatforms(own, Date.now())), g => g.platform))
      .map(([pl, l]) => tx('CAL_GAP', PLATFORMS[pl] || pl, listed([...l.slice(0, 12).map(g => short(g.day)), l.length > 12 && '…'])));
    const inView = own.filter(p => +new Date(p.publishAt) >= first && +new Date(p.publishAt) < last);
    const clashLines = clashes(inView).map(c => tx('CAL_CLASH', PLATFORMS[c.platform] || c.platform, new Date(c.a.publishAt).toLocaleString(lang(), { dateStyle: 'short', timeStyle: 'short' }), hhmm(c.b)));
    return [...clashLines, ...gapLines];
  }, [posts, fPlat, view, days, cursor, first, last]);

  const step = n => setCursor(c => view === 'month' ? new Date(c.getFullYear(), c.getMonth() + n, 1) : addDays(c, 7 * n));
  const goToday = () => { const t = new Date(); setCursor(t); setFocus(t); setPicked(t); };
  const onKey = e => {
    const n = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }[e.key];
    if (!n || e.altKey || e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    const d = addDays(focus, n);
    byKey.current = true; setFocus(d);
    if (d < days[0] || d > days.at(-1)) setCursor(d);
  };
  const pick = d => { setPicked(d); setFocus(d); edited.current = ''; setEditing(null); setMsg(null); };

  const [moving, setMoving] = useState(false); // Save pressed again while the move is on its way would move it twice
  const move = async (p, to, again = false) => {
    setMoving(true);
    try {
      await postCoded(`/api/calendar/posts/${p.id}/move`, { publishAt: to.toISOString(), again });
      await load(); // first, so the row's button is there again when the focus goes back to it
      setMsg({ ok: true, text: tx('CAL_MOVED') }); setEditing(null);
    } catch (e) {
      // the same post stands at that time already: asked as the Post page asks, naming it and its time; no leaves the post where it was
      if (again || e.code !== 'POST_ALREADY_SCHEDULED' || !e.args?.[2]) return setMsg({ text: e.message });
      const [name, title, time] = e.args;
      if (confirm(tx('POST_ALREADY_SCHEDULED', name, '\u0001', when(time)).replace('\u0001', () => title) + '\n\n' + tx('CAL_MOVE_ANYWAY'))) return await move(p, to, true);
    } finally { setMoving(false); }
  };
  const dropped = useRef(false);
  const drop = (e, d) => {
    e.preventDefault(); setOver('');
    if (moving || dropped.current) return; // a second drop while the first move is on its way would move it twice (the ref: before the page drew "moving")
    const p = posts.find(x => x.id === e.dataTransfer.getData('text/plain'));
    if (p?.status === 'scheduled' && !sameDay(new Date(p.publishAt), d)) { dropped.current = true; move(p, atDay(d, new Date(p.publishAt))).finally(() => { dropped.current = false; }); }
  };

  const title = view === 'month' ? cursor.toLocaleDateString(lang(), { month: 'long', year: 'numeric' })
    : `${days[0].toLocaleDateString(lang(), { day: 'numeric', month: 'short' })} – ${days[6].toLocaleDateString(lang(), { day: 'numeric', month: 'short', year: 'numeric' })}`;
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const dayPosts = picked ? perDay[dayKey(picked)] || [] : [];
  // the one day Tab reaches: the focused day, or the first of the shown month once the user paged away from it
  const home = days.some(d => sameDay(d, focus)) ? focus : days.find(d => view !== 'month' || d.getMonth() === cursor.getMonth());

  return <>
    <Card title={tx('CAL_TITLE')}>
      {others.length > 0 && <p className="warn" role="alert" id="cal-machines">{tx('OTHER_MACHINE_SAME_DATA', listed(others))}</p>}
      <ErrorBanner error={loadErr} onRetry={load} />
      <Toolbar className="cal-bar"
        left={<>
          <Button size="sm" id="cal-prev" aria-label={tx('CAL_PREV')} onClick={() => step(-1)}>‹</Button>
          <Button size="sm" id="cal-today" onClick={goToday}>{tx('CAL_TODAY')}</Button>
          <Button size="sm" id="cal-next" aria-label={tx('CAL_NEXT')} onClick={() => step(1)}>›</Button>
          <h3 aria-live="polite">{title}</h3>
          <Button size="sm" className={view === 'month' ? 'on' : ''} aria-pressed={view === 'month'} id="cal-month" onClick={() => setView('month')}>{tx('CAL_MONTH')}</Button>
          <Button size="sm" className={view === 'week' ? 'on' : ''} aria-pressed={view === 'week'} id="cal-week" onClick={() => setView('week')}>{tx('CAL_WEEK')}</Button>
        </>}
        right={<span className="cal-filter">
          <Select id="cal-plat" aria-label={tx('PLATFORM')} value={fPlat} onChange={setFPlat} options={[['', tx('ALL_PLATFORMS')], ...Object.entries(PLATFORMS)]} />
          <Select id="cal-state" aria-label={tx('STATUS')} value={fState} onChange={setFState} options={[['', tx('CAL_ALL_STATES')], ...Object.entries(states)]} />
        </span>} />
      <p className="hint" id="cal-zone" style={{ margin: '0 0 8px' }}>{tx('CAL_ZONE', zone)}</p>
      <div ref={grid} className={'cal-grid cal-' + view} role="group" aria-label={title} onKeyDown={onKey} id="cal-grid">
        {days.slice(0, 7).map(d => <div key={'h' + d.getDay()} className="cal-head" aria-hidden="true" translate="no">{d.toLocaleDateString(lang(), { weekday: 'short' })}</div>)}
        {days.map(d => {
          const k = dayKey(d), l = perDay[k] || [], cap = view === 'week' ? 99 : 3;
          return <button type="button" key={k} data-day={k} id={'cal-d-' + k} tabIndex={sameDay(d, home) ? 0 : -1}
            aria-current={sameDay(d, today) ? 'date' : undefined} aria-pressed={!!picked && sameDay(d, picked)}
            aria-label={[...new Set(l.filter(p => p.sessionRisk).map(riskText))].reduce((all, t) => glue('SENTENCE_THEN', all, t), named(d.toLocaleDateString(lang(), { dateStyle: 'full' }), tx('CAL_DAY_COUNT', l.length)))}
            className={'cal-day' + (view === 'month' && d.getMonth() !== cursor.getMonth() ? ' out' : '') + (sameDay(d, today) ? ' today' : '') + (picked && sameDay(d, picked) ? ' sel' : '') + (over === k ? ' over' : '')}
            onClick={() => pick(d)} onFocus={() => setFocus(d)}
            onDragOver={e => { e.preventDefault(); setOver(k); }} onDragLeave={() => setOver('')} onDrop={e => drop(e, d)}>
            <span className="cal-num">{d.getDate()}</span>
            {l.slice(0, cap).map(p => <span key={p.id} className={'cal-ent cal-s-' + p.status} draggable={p.status === 'scheduled'} title={`${hhmm(p)} · ${states[p.status] || p.status} · ${p.title}${p.sessionRisk ? ' · ' + riskText(p) : ''}`}
              onDragStart={e => { e.dataTransfer.setData('text/plain', p.id); e.dataTransfer.effectAllowed = 'move'; }}>
              <span className="tm">{hhmm(p)}</span><span className="cal-mark" title={PLATFORMS[p.platform]}>{MARK[p.platform] || p.platform}</span>
              <span className={'cal-ico-' + p.status} aria-hidden="true">{ICON_PATH[p.status] && <Icon d={ICON_PATH[p.status]} size={12} />}</span>
              {p.sessionRisk && <span className="warn" aria-hidden="true"><Icon d={I.alert} size={12} /></span>}
              <span className="t" translate="no">{p.title}</span>
            </span>)}
            {l.length > cap && <span className="cal-more">{tx('CAL_MORE', l.length - cap)}</span>}
          </button>;
        })}
      </div>
      <p className="hint">{tx('CAL_KEYS')}</p>
      {notes.length > 0 && <div className="cal-notes" id="cal-notes"><strong>{tx('CAL_NOTES')}</strong><ul>{notes.map(n => <li key={n}>{n}</li>)}</ul><p className="hint">{tx('CAL_RULE')}</p></div>}
      <ExcelBar list="posts" onDone={load} />
    </Card>
    {picked && <Card title={picked.toLocaleDateString(lang(), { dateStyle: 'full' })} id="cal-day-card">
      {dayPosts.length ? <ul className="cal-list">{dayPosts.map(p => <li key={p.id} id={'cal-p-' + p.id}>
        <span className="grow"><b>{hhmm(p)}</b> <span className="cal-mark">{MARK[p.platform] || p.platform}</span> {PLATFORMS[p.platform] || p.platform} · <StatusBadge tone={TONE[p.status] || 'neutral'} className={'cal-ico-' + p.status}>{states[p.status] || p.status}</StatusBadge>
          <br /><span translate="no">{p.title}</span>{p.link && <> <a href={p.link} target="_blank" rel="noopener noreferrer" style={{ color: 'var(--accent)' }}>{tx('OPEN_POST')}</a></>}
          {p.sessionRisk && <><br /><span className="warn">{riskText(p)}</span> <Button size="sm" className="cal-reconnect" onClick={() => go('connect')}>{tx('CONNECT_ACCOUNT')}</Button></>}</span>
        {editing?.id === p.id ? <>
          <Text type="datetime-local" id="cal-when" autoFocus aria-label={tx('CAL_NEW_TIME')} value={editing.value} onChange={v => setEditing({ id: p.id, value: v })} />
          <Button size="sm" variant="accent" id="cal-save" disabled={!editing.value || moving} onClick={() => move(p, new Date(editing.value))}>{tx('SAVE')}</Button>
          <Button size="sm" onClick={() => setEditing(null)}>{tx('CANCEL')}</Button>
        </> : <>
          {p.status === 'scheduled' ? <Button size="sm" id={'cal-edit-' + p.id} aria-label={named(tx('CAL_CHANGE_TIME'), about(p))} onClick={() => setEditing({ id: p.id, value: toInput(new Date(p.publishAt)) })}>{tx('CAL_CHANGE_TIME')}</Button>
            : <span className="hint" style={{ margin: 0 }}>{tx('CAL_CANNOT_MOVE')}</span>}
          <Button size="sm" aria-label={named(tx('CAL_OPEN_IN_SCHEDULE'), about(p))} onClick={() => { patchDraft({ postFocus: p.id }); go('post'); }}>{tx('CAL_OPEN_IN_SCHEDULE')}</Button>
        </>}
      </li>)}</ul> : <Empty>{tx('CAL_NO_POSTS_DAY')}</Empty>}
      <Button size="sm" id="cal-add" style={{ marginTop: 10 }} onClick={() => { patchDraft({ postWhen: dayKey(picked) + 'T09:00' }); go('post'); }}>{tx('CAL_ADD_POST')}</Button>
      <Msg msg={msg} />
    </Card>}
    {!picked && <Msg msg={msg} />}
  </>;
}

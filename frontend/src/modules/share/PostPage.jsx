/* New post + schedule. The app itself runs the schedule, so it must be open at posting time. */
import { tx, fromServer, named, listed, LANGUAGES } from '../../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useApp } from '../../context.jsx';
import { api } from '../../lib/api.js';
import { check, hasAffiliate, perKey, suggestText, withDisclosure } from '../../lib/postText.js';
import { Card, Field, Select, Text, Area, Check, PathInput, Msg } from '../../components/ui.jsx';
import CommentDialog from './CommentDialog.jsx';
import LinkInsert from './LinkInsert.jsx';
import { PLATFORMS, postCoded, useOtherMachines, withLink } from './social.js';
import { useRows } from './useRows.jsx';
const STATUS = { scheduled: tx('SCHEDULED_2'), uploading: tx('POSTING'), done: tx('POSTED'), error: tx('ERROR_2'), missed: tx('OVERDUE_APP_WAS_OFF') };
/* the error codes of a post that may already be online (SocialPost.Unsure on the server) */
const UNSURE = ['PUBLISH_RESULT_UNKNOWN_CHECK_PAGE', 'APP_CLOSED_WHILE_POSTING_CHECK_PAGE'];

/* "12/100", red when over; the unit follows a count in bytes */
const Count = ({ c, label, unit = '' }) => <span className={c.over ? 'warn' : ''} style={c.over ? { fontWeight: 600 } : undefined}>{label} {c.used}/{c.max}{unit}</span>;
/* product-book links waiting for their post to be online: [{ links: [link id], posts: [post id] }], kept across restarts */
const loadPending = () => { try { return JSON.parse(localStorage.getItem('vt-post-links')) || []; } catch { return []; } };
const savePending = l => { try { localStorage.setItem('vt-post-links', JSON.stringify(l.map(w => w.at ? w : { ...w, at: Date.now() }))); } catch { /* full */ } };
/* tells the product book which post carries a link; shortcut: one link record per sub id, so a link sent to several platforms records the first post online only */
const tellBook = async (posts, asked) => {
  const finished = new Set();
  for (const w of loadPending()) {
    const mine = posts.filter(p => w.posts.includes(p.id)), on = mine.find(p => p.status === 'done' && (p.remoteId || p.link));
    if (!mine.length && (w.at || 0) < asked) finished.add(w.posts.join()); // the posts were deleted (a list asked for before they were made does not say so)
    if (!on) continue;
    try {
      await Promise.all(w.links.map(id => api('/api/products/links/' + id, { method: 'PUT', body: { platform: on.platform, postId: on.remoteId || '', postLink: on.link || '' } })));
      finished.add(w.posts.join());
    } catch (e) { if (e.status === 404) finished.add(w.posts.join()); } // a link deleted from the book; else try again at the next refresh
  }
  if (finished.size) savePending(loadPending().filter(w => !finished.has(w.posts.join())));
};
/* a time as the page's language writes it (as the calendar does) */
const when = d => new Date(d).toLocaleString(document.documentElement.lang || 'vi');
/* what the search box looks in: the row as drawn */
const postText = p => [when(p.publishAt), PLATFORMS[p.platform] || p.platform, p.title, p.link, p.remoteId, STATUS[p.status] || p.status, fromServer(p.errorCode, p.errorArgs, p.error)].join(' ');
const loadDisclosure = () => { try { const d = JSON.parse(localStorage.getItem('vt-post-disclosure')); return { on: d?.on !== false, texts: d?.texts || {} }; } catch { return { on: true, texts: {} }; } };

export default function PostPage({ active }) {
  const { s, draft, patchDraft, go } = useApp();
  const [v, setV] = useState({ path: '', videoUrl: '', when: '', privacy: 'public', synthetic: true, kids: false, to: [], upNow: false });
  const onlyYT = v.to.join() === 'youtube'; // 2.1 F1: "upload now, YouTube schedules" exists for YouTube alone; mixed targets ride the usual schedule
  const [videos, setVideos] = useState([]);
  const [posts, setPosts] = useState([]);
  const { rows: drawn, find, more, upTo } = useRows(posts, postText, 'po-find');
  const [msg, setMsg] = useState(null);
  const [box, setBox] = useState(null); // a published post to comment, or {} to add an existing one
  const [own, setOwn] = useState({}); // a comment per platform; '' = the common one
  const [each, setEach] = useState(false);
  const seeded = useRef(false), read = useRef({}); // read: the per-platform default comments as last read or saved
  const [limits, setLimits] = useState(null); // the table of limits per platform, from the server
  const [templates, setTemplates] = useState([]);
  const [made, setMade] = useState([]); // links the app made on this page
  const [bookLinks, setBookLinks] = useState([]); // those made from the product book: { id, link }
  const [disc, setDisc] = useState(loadDisclosure);
  const [askLang, setAskLang] = useState('');
  const [perOpen, setPerOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState(null);
  const others = useOtherMachines(active);
  const sending = useRef(false); // Schedule is on its way: a second press sends nothing (the button stays on, so the focus stays on it)
  const set = k => value => setV(o => ({ ...o, [k]: value }));
  const setDraft = k => value => patchDraft({ [k]: value });
  const loadPosts = useCallback(() => { const asked = Date.now(); return api('/api/social/posts').then(l => { setPosts(l); tellBook(l, asked); }).catch(e => setMsg({ text: e.message })); }, []);
  useEffect(() => { // a day handed over by the calendar's "add a post on this day"
    if (active && draft.postWhen) { setV(o => ({ ...o, when: draft.postWhen })); patchDraft({ postWhen: '' }); }
  }, [active, draft.postWhen, patchDraft]);
  useEffect(() => { // a post handed over by the calendar: its row, once the list has it
    if (!active || !draft.postFocus) return;
    const post = posts.find(p => p.id === draft.postFocus);
    if (post && !drawn.includes(post)) return upTo(post); // beyond the rows drawn, or hidden by a search: this runs again once it is drawn
    const row = document.getElementById('po-row-' + draft.postFocus);
    if (row) { row.scrollIntoView({ block: 'center' }); row.focus(); }
    if (row || posts.length) patchDraft({ postFocus: '' });
  }, [active, draft.postFocus, posts, drawn, patchDraft]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (!active) return;
    api('/api/social/videos').then(setVideos).catch(() => {});
    loadPosts();
    const timer = setInterval(loadPosts, 5000);
    return () => clearInterval(timer);
  }, [active, loadPosts]);
  useEffect(() => {
    if (!active) return;
    api('/api/post/limits').then(setLimits).catch(() => {});
    api('/api/social/affiliate').then(setTemplates).catch(() => {});
  }, [active]);
  useEffect(() => { try { localStorage.setItem('vt-post-disclosure', JSON.stringify(disc)); } catch { /* full */ } }, [disc]);
  useEffect(() => { // the saved default comment, once: a box the user cleared stays empty
    if (!active || seeded.current) return;
    seeded.current = true;
    api('/api/social/comment-defaults').then(d => {
      const per = d.platforms || {};
      read.current = per; setOwn(per); setEach(Object.keys(per).length > 0);
      if (d.comment) patchDraft(o => o.comment ? {} : { comment: d.comment });
    }).catch(() => {});
  }, [active, patchDraft]);
  useEffect(() => { // a default saved on the Affiliate page is read again the next time this page opens
    const again = () => { seeded.current = false; };
    window.addEventListener('vt-comment-default', again);
    return () => window.removeEventListener('vt-comment-default', again);
  }, []);
  const saveDefault = async () => { // the per-platform texts changed here, onto those saved now (an affiliate link saved meanwhile stays)
    try {
      const d = await api('/api/social/comment-defaults'), platforms = { ...d.platforms };
      for (const p of new Set([...Object.keys(read.current), ...Object.keys(own)])) if ((own[p] || '') !== (read.current[p] || '')) { if (own[p]) platforms[p] = own[p]; else delete platforms[p]; }
      await api('/api/social/comment-defaults', { body: { comment: draft.comment, platforms } }); read.current = platforms; setMsg({ ok: true, text: tx('DEFAULT_COMMENT_SAVED') });
    } catch (e) { setMsg({ text: e.message }); }
  };

  /* the text each selected platform receives: its own text or the common one, with the disclosure line where an affiliate link is */
  const lang = ['vi', 'en'].includes(draft.lang) ? draft.lang : ['vi', 'en'].includes(localStorage.getItem('vt-lang')) ? localStorage.getItem('vt-lang') : 'vi';
  const line = disc.texts[lang] ?? limits?.disclosure?.[lang] ?? '';
  const own1 = draft.per && draft.perFor === perKey(draft.title, draft.description) ? draft.per : {};
  const rows = v.to.map(p => {
    const l = limits?.platforms.find(x => x.platform === p);
    const b = own1[p] || { title: draft.title, description: draft.description };
    if (!l) return { p, title: b.title, description: b.description, status: 'none' };
    const aff = hasAffiliate([b.description, own[p] || draft.comment], made, templates);
    const d = aff && disc.on ? withDisclosure(l, b.title, b.description, line) : { description: b.description, status: 'none' };
    return { p, l, aff, title: b.title, description: d.description, status: d.status, c: check(l, b.title, d.description) };
  });
  const anyAffiliate = rows.some(r => r.aff) || (!v.to.length && hasAffiliate([draft.description, draft.comment], made, templates));

  const suggest = async () => {
    setBusy(true); setNote(null);
    try {
      const m = await suggestText(draft.jobId, s, askLang);
      patchDraft({ title: m.title, description: m.description, per: m.platforms, perFor: perKey(m.title, m.description), lang: m.lang });
      setPerOpen(true);
      setNote(m.aiError ? { text: tx('AI_DID_NOT_ANSWER_TEXT_MADE_LOCALLY', m.aiError) } : { ok: true, text: m.mode === 'ai' ? tx('TEXT_WRITTEN_BY_AI_CUT_TO_LIMITS') : tx('TEXT_MADE_FROM_SUBTITLES_LOCALLY') });
    } catch (e) { setNote({ text: e.message }); }
    setBusy(false);
  };
  const setOwnText = (p, field) => value => patchDraft(d => ({ per: { ...d.per, [p]: { ...d.per?.[p], [field]: value } } }));

  const submit = async () => {
    if (sending.current) return;
    const at = v.when ? new Date(v.when) : null;
    if (!v.to.length) return setMsg({ text: tx('CHOOSE_WHERE_TO_POST') });
    const over = rows.find(r => r.c?.over);
    if (over) return setMsg({ text: tx('TEXT_TOO_LONG_FOR_PLATFORM', PLATFORMS[over.p]) });
    const nofit = rows.find(r => r.status === 'nofit');
    if (nofit) return setMsg({ text: tx('DISCLOSURE_DOES_NOT_FIT', PLATFORMS[nofit.p]) });
    if (!confirm(tx('POST_TO', draft.title, listed(v.to.map(p => PLATFORMS[p])), at ? (tx('AT') + ' ') + when(at) : tx('RIGHT_NOW')))) return;
    sending.current = true;
    try {
      const texts = [draft.description, draft.comment, ...rows.map(r => r.description), ...v.to.map(p => own[p])];
      const linkIds = bookLinks.filter(b => texts.some(t => t?.includes(b.link))).map(b => b.id);
      const before = linkIds.length ? new Set((await api('/api/social/posts')).map(p => p.id)) : null; // the server answers no ids: the new posts are the ones not here
      // ONE request with the text of each platform: the server checks them all before it stores any, so a refusal schedules none
      const send = again => postCoded(v.upNow && onlyYT && at ? '/api/social/publish' : '/api/social/posts', { platforms: rows.map(r => r.p), jobId: draft.jobId, localPath: v.path, videoUrl: v.videoUrl.trim(), title: draft.title, description: draft.description,
        titles: Object.fromEntries(rows.map(r => [r.p, r.title || ''])), descriptions: Object.fromEntries(rows.map(r => [r.p, r.description || ''])),
        comment: draft.comment, comments: Object.fromEntries(rows.map(r => [r.p, own[r.p] || ''])), privacy: v.privacy, madeForKids: v.kids, synthetic: v.synthetic, publishAt: at && at.toISOString(), again });
      try { await send(false); }
      catch (e) {
        // the same post is in the schedule already (another press, tab or the window): asked, naming it and its time, then sent with again
        if (e.code !== 'POST_ALREADY_SCHEDULED' || !e.args?.[2]) throw e;
        const [name, title, time] = e.args;
        if (!confirm(tx('POST_ALREADY_SCHEDULED', name, '\u0001', when(time)).replace('\u0001', () => title) + '\n\n' + tx('SCHEDULE_ONE_MORE_POST'))) return;
        await send(true);
      }
      setMsg({ ok: true, text: tx('SCHEDULED_3') });
      if (before) {
        const added = (await api('/api/social/posts')).filter(p => !before.has(p.id) && v.to.includes(p.platform)).map(p => p.id);
        if (added.length) savePending([...loadPending(), { links: linkIds, posts: added }]);
        setBookLinks([]);
      }
      loadPosts();
    } catch (e) { setMsg({ text: e.message }); } finally { sending.current = false; }
  };
  const act = async (question, request) => {
    if (!confirm(question)) return;
    try { await request(); loadPosts(); } catch (e) { setMsg({ text: e.message }); }
  };

  return <>
    <Card title={tx('NEW_POST_2')}>
      <label className="f">{tx('VIDEOS_MADE_IN_THE_APP')}</label>
      <Select id="po-job" value={draft.jobId} onChange={setDraft('jobId')} options={[['', tx('ENTER_A_PATH_BELOW')], ...videos.map(x => [x.id, `${x.name} (${when(x.created)})`])]} />
      <label className="f">{tx('VIDEO_FILE_MACHINE')}</label>
      <PathInput id="po-path" value={v.path} onChange={set('path')} placeholder={tx('EXAMPLE_VIDEO_PATH')} />
      <label className="f">{tx('TITLE')}</label><Text id="po-title" maxLength="100" value={draft.title} onChange={setDraft('title')} />
      <label className="f">{tx('DESCRIPTION')}</label><Area id="po-desc" rows="3" maxLength="5000" value={draft.description} onChange={setDraft('description')} />
      <div className="checks" style={{ marginTop: 12 }}>{Object.entries(PLATFORMS).map(([k, n]) =>
        <Check key={k} checked={v.to.includes(k)} onChange={on => set('to')(on ? [...v.to, k] : v.to.filter(x => x !== k))}>{n}</Check>)}</div>
      <div id="po-limits" style={{ marginTop: 8 }}>{rows.filter(r => r.c).map(r => <p key={r.p} className="hint" style={{ margin: '2px 0' }}>{named(<b>{PLATFORMS[r.p]}</b>, <>
        {r.c.title && <><Count c={r.c.title} label={tx('TITLE')} /> · </>}
        <Count c={r.c.description} label={r.l.hasTitle ? tx('DESCRIPTION') : tx('TEXT_WITH_TITLE_ON_TOP')} unit={r.c.description.bytes ? ' B' : ''} />
        {r.l.tags > 0 && <> · <Count c={r.c.tags} label={tx('HASHTAGS')} /></>}{r.status === 'added' && <> · {tx('DISCLOSURE_ADDED')}</>}</>)}</p>)}</div>
      <details id="po-per" open={perOpen || Object.keys(own1).length > 0} onToggle={e => setPerOpen(e.currentTarget.open)} style={{ marginTop: 10 }}>
        <summary>{tx('TEXT_FOR_EACH_PLATFORM')}</summary>
        <p className="hint">{tx('TEXT_FOR_EACH_PLATFORM_HINT')}</p>
        <div className="grid">
          <Field label={tx('LANGUAGE_OF_THE_TEXT')}><Select id="po-lang" value={s.refine ? askLang : ''} onChange={setAskLang} disabled={!s.refine}
            options={[['', tx('LANGUAGE_OF_THE_VIDEO')], ...LANGUAGES.map(([c, name]) => [c, c === 'vi' ? tx('VIETNAMESE') : name])]} /></Field>
        </div>
        {!s.refine && <p className="hint">{tx('NO_AI_TEXT_IN_VIDEO_LANGUAGE_ONLY')}</p>}
        <button type="button" className="pick" id="po-suggest" disabled={busy || !draft.jobId} onClick={suggest}>{busy ? tx('AI_IS_WRITING') : tx('SUGGEST_TEXT_FOR_EACH_PLATFORM')}</button>
        {!draft.jobId && <span className="hint"> {tx('CHOOSE_A_VIDEO_MADE_IN_THE_APP_FIRST')}</span>}
        <Msg msg={note} />
        {rows.filter(r => own1[r.p] && r.l).map(r => <div key={r.p} style={{ marginTop: 8 }}><b>{PLATFORMS[r.p]}</b>
          {r.l.hasTitle && <Text id={'po-own-title-' + r.p} aria-label={PLATFORMS[r.p] + ' · ' + tx('TITLE')} value={own1[r.p].title ?? ''} onChange={setOwnText(r.p, 'title')} />}
          <Area id={'po-own-desc-' + r.p} aria-label={PLATFORMS[r.p] + ' · ' + tx('DESCRIPTION')} rows="3" value={own1[r.p].description ?? ''} onChange={setOwnText(r.p, 'description')} /></div>)}
      </details>
      {anyAffiliate && <div id="po-disclosure" style={{ marginTop: 10 }}>
        <Check id="po-disc-on" checked={disc.on} onChange={on => setDisc(d => ({ ...d, on }))}>{tx('ADD_AFFILIATE_DISCLOSURE_LINE')}</Check>
        {rows.filter(r => r.status === 'nofit').map(r => <p key={r.p} className="warn">{tx('DISCLOSURE_DOES_NOT_FIT', PLATFORMS[r.p])}</p>)}
        <details style={{ marginTop: 6 }}><summary>{tx('DISCLOSURE_LINE_SETTINGS')}</summary>
          {LANGUAGES.map(([c, n]) => <Field key={c} label={c === 'vi' ? tx('VIETNAMESE') : n}><Area id={'po-disc-' + c} rows="2" maxLength="300" value={disc.texts[c] ?? limits?.disclosure?.[c] ?? ''} onChange={text => setDisc(d => ({ ...d, texts: { ...d.texts, [c]: text } }))} /></Field>)}
          <button type="button" className="pick" onClick={() => setDisc(d => ({ ...d, texts: {} }))}>{tx('RESTORE_DEFAULT_DISCLOSURE')}</button>
          <p className="hint">{tx('DISCLOSURE_LINE_HINT')}</p>
        </details>
      </div>}
      <label className="f" htmlFor="po-comment">{tx('FIRST_COMMENT_PUT_LINK_HERE_EMPTY')}</label><Area id="po-comment" rows="3" maxLength="2000" value={draft.comment} onChange={setDraft('comment')} />
      <LinkInsert id="po" active={active} product={draft.url} platform={v.to.length === 1 ? v.to[0] : ''}
        onLink={r => { setMade(m => [...m, r.link]); if (r.id) setBookLinks(b => [...b, { id: r.id, link: r.link }]); patchDraft(d => ({ comment: withLink(d.comment, r) })); }} />
      {(v.to.length > 1 || (each && v.to.length > 0)) && <details id="po-each" open={each} onToggle={e => setEach(e.currentTarget.open)} style={{ marginTop: 10 }}>
        <summary>{tx('DIFFERENT_COMMENT_PER_PLATFORM')}</summary>
        <p className="hint">{tx('EMPTY_USES_COMMON_COMMENT')}</p>
        {v.to.map(p => <Field key={p} label={PLATFORMS[p]}><Area id={'po-comment-' + p} rows="2" maxLength={p === 'threads' ? 500 : 2000} value={own[p] || ''} onChange={t => setOwn(o => ({ ...o, [p]: t }))} placeholder={draft.comment} /></Field>)}
      </details>}
      <button type="button" className="pick" id="po-default" style={{ marginTop: 8 }} onClick={saveDefault}>{tx('SAVE_AS_DEFAULT_COMMENT')}</button>
      <label className="f">{tx('PUBLIC_VIDEO_LINK_THREADS_OPTIONAL_HTTPS')}</label>
      <Text type="url" value={v.videoUrl} onChange={set('videoUrl')} placeholder="https://…/video.mp4" />
      <p className="hint">{tx('THREADS_DOES_NOT_ACCEPT_LOCAL_FILES')}</p>
      <div className="grid" style={{ marginTop: 10 }}>
        <Field label={tx('POST_TIME_EMPTY_NOW')}><Text type="datetime-local" value={v.when} onChange={set('when')} /></Field>
        <Field label={tx('VISIBILITY_YOUTUBE')}><Select value={v.privacy} onChange={set('privacy')} options={[['public', tx('PUBLIC')], ['unlisted', tx('UNLISTED')], ['private', tx('PRIVATE')]]} /></Field>
      </div>
      <div className="checks" style={{ marginTop: 10 }}>
        <Check checked={v.synthetic} onChange={set('synthetic')}>{tx('CONTAINS_AI_GENERATED_VOICE_VISUALS_DECLARED')}</Check>
        <Check checked={v.kids} onChange={set('kids')}>{tx('MADE_FOR_KIDS_2')}</Check>
        {onlyYT && v.when && <Check checked={v.upNow} onChange={set('upNow')}>{tx('UPLOAD_NOW_SCHEDULE_YOUTUBE')}</Check>}
      </div>
      <button type="button" className="go" id="po-go" style={{ marginTop: 12 }} onClick={submit}>{tx('SCHEDULE')}</button><Msg msg={msg} />
      <p className="hint">{v.upNow && onlyYT && v.when ? tx('UPLOAD_NOW_SCHEDULE_YOUTUBE_HINT') : tx('SCHEDULE_RUN_BY_APP_MACHINE_MUST')}</p>
    </Card>
    <Card title={tx('POSTING_SCHEDULE')}>
      {others.length > 0 && <p className="warn" role="alert" id="po-machines">{tx('OTHER_MACHINE_SAME_DATA', listed(others))}</p>}
      <button type="button" className="pick" id="po-add-existing" style={{ marginBottom: 10 }} onClick={() => setBox({})}>{tx('ADD_EXISTING_POST')}</button>
      {posts.length > 0 && find}
      {posts.length ? <table className="lt"><tbody><tr><th>{tx('POST_TIME')}</th><th>{tx('POSTING_DESTINATION')}</th><th>{tx('TITLE')}</th><th>{tx('STATUS')}</th><th /></tr>
        {drawn.map(p => { const retry = p.status === 'error' || p.status === 'missed' || (p.status === 'done' && p.commentStatus === 'error'), err = fromServer(p.errorCode, p.errorArgs, p.error); return <tr key={p.id} id={'po-row-' + p.id} tabIndex={-1}>
          <td>{when(p.publishAt)}</td><td>{PLATFORMS[p.platform] || p.platform}</td><td translate="no">{p.title}{p.link && <>{p.title && ' '}<a href={p.link} target="_blank" rel="noopener noreferrer" style={{ color: 'var(--accent)' }}>{tx('OPEN_POST')}</a></>}{p.remoteId && <><br /><span className="hint">ID {p.remoteId}</span></>}</td>
          <td>{STATUS[p.status] || p.status}{p.added && ' · ' + tx('ADDED_BY_LINK')}{p.commentStatus === 'done' && ' ' + tx('COMMENTED')}{err && <><br /><span className="warn">{err}</span></>}
            {p.sessionRisk && <><br /><span className="warn">{tx(p.sessionRisk === 'reconnect' ? 'SESSION_RISK_RECONNECT' : 'SESSION_RISK_EXPIRES')}</span> <button type="button" className="pick po-reconnect" onClick={() => go('connect')}>{tx('CONNECT_ACCOUNT')}</button></>}</td>
          <td className="act">
            {p.status === 'done' && p.remoteId && <><button type="button" className="pick" onClick={() => setBox(p)}>{tx('COMMENT')}</button>{' '}</>}
            {retry && <button type="button" className="pick" onClick={() => {
              // may already be online (SocialPost.Unsure): the question carries the "check the page" sentence, the server wants ?sure=true
              const unsure = p.status !== 'missed' && UNSURE.includes(p.errorCode), ask = p.status === 'done' ? tx('RESEND_COMMENT') : tx('POST_RIGHT_NOW');
              act(unsure ? `${err}\n\n${named(PLATFORMS[p.platform] || p.platform, p.title)}${p.link ? '\n' + p.link : ''}\n\n${ask}` : tx('POST_RIGHT_NOW'),
                () => api(`/api/social/posts/${p.id}/retry${unsure ? `?sure=true&seen=${p.tries ?? 0}` : ''}`, { body: {} })); // seen: a try made since this list was read is refused (409)
            }}>{p.status === 'done' ? tx('RESEND_COMMENT') : tx('POST_NOW')}</button>}{' '}
            <button type="button" className="pick" onClick={() => act(tx('REMOVE_FROM_LIST_VIDEOS_ALREADY_POSTED'), () => api('/api/social/posts/' + p.id, { method: 'DELETE' }))}>{tx('DELETE')}</button>
          </td></tr>; })}
      </tbody></table> : <p className="hint">{tx('NO_POSTS_YET')}</p>}
      {more}
    </Card>
    {box && <CommentDialog post={box.id ? box : null} unsure={UNSURE} onClose={() => setBox(null)} onDone={loadPosts} />}
  </>;
}

/* New post + schedule. The app itself runs the schedule, so it must be open at posting time. */
import { tx, listed } from '../../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { useAsyncList } from '../../hooks/useAsyncList.js';
import { api } from '../../lib/api.js';
import { check, hasAffiliate, perKey, suggestText, withDisclosure } from '../../lib/postText.js';
import { Card } from '../../components/ui.jsx';
import CommentDialog from './CommentDialog.jsx';
import PostComposer from './post/PostComposer.jsx';
import PostTargets from './post/PostTargets.jsx';
import PostScheduleCard from './post/PostScheduleCard.jsx';
import { UNSURE, loadPending, savePending, loadDisclosure, postText, tellBook } from './post/postHelpers.js';
import { PLATFORMS, postCoded, useOtherMachines } from './social.js';
import { when } from '../../lib/format.js';
import { useRows } from './useRows.jsx';
const EMPTY = [];

export default function PostPage({ active }) {
  const { s, draft, patchDraft, go } = useApp();
  const [v, setV] = useState({ path: '', videoUrl: '', when: '', privacy: 'public', synthetic: true, kids: false, to: [], upNow: false });
  const onlyYT = v.to.join() === 'youtube'; // 2.1 F1: "upload now, YouTube schedules" exists for YouTube alone; mixed targets ride the usual schedule
  const { items: madeVideos } = useAsyncList('/api/social/videos', { active });
  const videos = madeVideos || EMPTY;
  const { items: scheduled, error: loadErr, reload: refetch } = useAsyncList('/api/social/posts', { active });
  const posts = scheduled || EMPTY; // null until the first answer
  const asked = useRef(Date.now()); // when the list on screen was asked for: one asked before a post was made says nothing about it
  const loadPosts = useCallback(() => { asked.current = Date.now(); refetch(); }, [refetch]);
  const { rows: drawn, find, more, upTo } = useRows(posts, postText, 'po-find');
  const [msg, setMsg] = useState(null), [box, setBox] = useState(null);
  const [own, setOwn] = useState({}), [each, setEach] = useState(false);
  const seeded = useRef(false), read = useRef({}), sending = useRef(false);
  const { items: limits } = useAsyncList('/api/post/limits', { active }); // the table of limits per platform, from the server; null until it is read
  const { items: madeTemplates } = useAsyncList('/api/social/affiliate', { active });
  const templates = madeTemplates || EMPTY;
  const [made, setMade] = useState([]), [bookLinks, setBookLinks] = useState([]);
  const [disc, setDisc] = useState(loadDisclosure), [askLang, setAskLang] = useState('');
  const [perOpen, setPerOpen] = useState(false), [busy, setBusy] = useState(false), [note, setNote] = useState(null);
  const others = useOtherMachines(active);
  const set = k => value => setV(o => ({ ...o, [k]: value }));
  const setDraft = k => value => patchDraft({ [k]: value });
  useEffect(() => { // a day handed over by the calendar's "add a post on this day"
    if (active && draft.postWhen) { setV(o => ({ ...o, when: draft.postWhen })); patchDraft({ postWhen: '' }); }
  }, [active, draft.postWhen, patchDraft]);
  useEffect(() => { // a recorded file handed over by the capture page's "post" button
    // the new file is not the job picked here: the server takes jobId over localPath, so a kept jobId would post the old video
    if (active && draft.postPath) { setV(o => ({ ...o, path: draft.postPath })); patchDraft({ postPath: '', jobId: '' }); }
  }, [active, draft.postPath, patchDraft]);
  useEffect(() => { // a post handed over by the calendar: its row, once the list has it
    if (!active || !draft.postFocus) return;
    const post = posts.find(p => p.id === draft.postFocus);
    if (post && !drawn.includes(post)) return upTo(post);
    const row = document.getElementById('po-row-' + draft.postFocus);
    if (row) { row.scrollIntoView({ block: 'center' }); row.focus(); }
    if (row || posts.length) patchDraft({ postFocus: '' });
  }, [active, draft.postFocus, posts, drawn, patchDraft]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (scheduled) tellBook(scheduled, asked.current); }, [scheduled]); // a product-book link whose post is online now
  useEffect(() => { // the schedule moves on its own: the app posts while this page stays open
    if (!active) return;
    const timer = setInterval(loadPosts, 5000);
    return () => clearInterval(timer);
  }, [active, loadPosts]);
  useEffect(() => { try { localStorage.setItem('vt-post-disclosure', JSON.stringify(disc)); } catch { /* full */ } }, [disc]);
  useEffect(() => {
    if (!active || seeded.current) return;
    seeded.current = true;
    api('/api/social/comment-defaults').then(d => {
      const per = d.platforms || {};
      read.current = per; setOwn(per); setEach(Object.keys(per).length > 0);
      if (d.comment) patchDraft(o => o.comment ? {} : { comment: d.comment });
    }).catch(() => {});
  }, [active, patchDraft]);
  useEffect(() => { const again = () => { seeded.current = false; }; window.addEventListener('vt-comment-default', again); return () => window.removeEventListener('vt-comment-default', again); }, []);

  const saveDefault = async () => {
    try {
      const d = await api('/api/social/comment-defaults'), platforms = { ...d.platforms };
      for (const p of new Set([...Object.keys(read.current), ...Object.keys(own)])) if ((own[p] || '') !== (read.current[p] || '')) { if (own[p]) platforms[p] = own[p]; else delete platforms[p]; }
      await api('/api/social/comment-defaults', { body: { comment: draft.comment, platforms } }); read.current = platforms; setMsg({ ok: true, text: tx('DEFAULT_COMMENT_SAVED') });
    } catch (e) { setMsg({ text: e.message }); }
  };

  const lang = ['vi', 'en'].includes(draft.lang) ? draft.lang : ['vi', 'en'].includes(localStorage.getItem('vt-lang')) ? localStorage.getItem('vt-lang') : 'vi';
  const line = disc.texts[lang] ?? limits?.disclosure?.[lang] ?? '';
  const own1 = draft.per && draft.perFor === perKey(draft.title, draft.description) ? draft.per : {};
  const rows = v.to.map(p => {
    const l = limits?.platforms.find(x => x.platform === p), b = own1[p] || { title: draft.title, description: draft.description };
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
      const before = linkIds.length ? new Set((await api('/api/social/posts')).map(p => p.id)) : null;
      const send = again => postCoded(v.upNow && onlyYT && at ? '/api/social/publish' : '/api/social/posts', { platforms: rows.map(r => r.p), jobId: draft.jobId, localPath: v.path, videoUrl: v.videoUrl.trim(), title: draft.title, description: draft.description,
        titles: Object.fromEntries(rows.map(r => [r.p, r.title || ''])), descriptions: Object.fromEntries(rows.map(r => [r.p, r.description || ''])),
        comment: draft.comment, comments: Object.fromEntries(rows.map(r => [r.p, own[r.p] || ''])), privacy: v.privacy, madeForKids: v.kids, synthetic: v.synthetic, publishAt: at && at.toISOString(), again });
      try { await send(false); }
      catch (e) {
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
  const act = async (question, request) => { if (!confirm(question)) return; try { await request(); loadPosts(); } catch (e) { setMsg({ text: e.message }); } };

  return <>
    <Card title={tx('NEW_POST_2')}>
      <PostComposer active={active} s={s} draft={draft} patchDraft={patchDraft} v={v} set={set} setDraft={setDraft} videos={videos} rows={rows} own1={own1}
        anyAffiliate={anyAffiliate} disc={disc} setDisc={setDisc} limits={limits} askLang={askLang} setAskLang={setAskLang} perOpen={perOpen} setPerOpen={setPerOpen}
        busy={busy} note={note} suggest={suggest} setOwnText={setOwnText} own={own} setOwn={setOwn} each={each} setEach={setEach} saveDefault={saveDefault} setMade={setMade} setBookLinks={setBookLinks} />
      <PostTargets v={v} set={set} rows={rows} onlyYT={onlyYT} submit={submit} msg={msg} />
    </Card>
    <PostScheduleCard others={others} loadErr={loadErr} loadPosts={loadPosts} posts={posts} find={find} drawn={drawn} more={more} setBox={setBox} act={act} go={go} />
    {box && <CommentDialog post={box.id ? box : null} unsure={UNSURE} onClose={() => setBox(null)} onDone={loadPosts} />}
  </>;
}

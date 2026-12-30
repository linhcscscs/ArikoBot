/* Post composer: video source, title/description, per-platform AI text, affiliate disclosure, and first comment. */
import { tx, LANGUAGES } from '../../../i18n/core.js';
import { Field, Select, Text, Area, Check, PathInput, Msg, Button } from '../../../components/ui.jsx';
import LinkInsert from '../LinkInsert.jsx';
import { PLATFORMS, withLink } from '../social.js';
import { when } from '../../../lib/format.js';

export default function PostComposer({
  active, s, draft, patchDraft, v, set, setDraft, videos, rows, own1,
  anyAffiliate, disc, setDisc, limits, askLang, setAskLang,
  perOpen, setPerOpen, busy, note, suggest, setOwnText,
  own, setOwn, each, setEach, saveDefault, setMade, setBookLinks,
}) {
  return <>
    <label className="f">{tx('VIDEOS_MADE_IN_THE_APP')}</label>
    <Select id="po-job" value={draft.jobId} onChange={setDraft('jobId')} options={[['', tx('ENTER_A_PATH_BELOW')], ...videos.map(x => [x.id, `${x.name} (${when(x.created)})`])]} />
    <label className="f">{tx('VIDEO_FILE_MACHINE')}</label>
    <PathInput id="po-path" value={v.path} onChange={set('path')} placeholder={tx('EXAMPLE_VIDEO_PATH')} />
    <label className="f">{tx('TITLE')}</label><Text id="po-title" maxLength="100" value={draft.title} onChange={setDraft('title')} />
    <label className="f">{tx('DESCRIPTION')}</label><Area id="po-desc" rows="3" maxLength="5000" value={draft.description} onChange={setDraft('description')} />

    <details id="po-per" open={perOpen || Object.keys(own1).length > 0} onToggle={e => setPerOpen(e.currentTarget.open)} style={{ marginTop: 10 }}>
      <summary>{tx('TEXT_FOR_EACH_PLATFORM')}</summary>
      <p className="hint">{tx('TEXT_FOR_EACH_PLATFORM_HINT')}</p>
      <div className="grid">
        <Field label={tx('LANGUAGE_OF_THE_TEXT')}><Select id="po-lang" value={s.refine ? askLang : ''} onChange={setAskLang} disabled={!s.refine}
          options={[['', tx('LANGUAGE_OF_THE_VIDEO')], ...LANGUAGES.map(([c, name]) => [c, c === 'vi' ? tx('VIETNAMESE') : name])]} /></Field>
      </div>
      {!s.refine && <p className="hint">{tx('NO_AI_TEXT_IN_VIDEO_LANGUAGE_ONLY')}</p>}
      <Button size="sm" id="po-suggest" busy={busy} disabled={!draft.jobId} onClick={suggest}>{busy ? tx('AI_IS_WRITING') : tx('SUGGEST_TEXT_FOR_EACH_PLATFORM')}</Button>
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
        <Button size="sm" onClick={() => setDisc(d => ({ ...d, texts: {} }))}>{tx('RESTORE_DEFAULT_DISCLOSURE')}</Button>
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
    <Button size="sm" id="po-default" style={{ marginTop: 8 }} onClick={saveDefault}>{tx('SAVE_AS_DEFAULT_COMMENT')}</Button>
    <label className="f">{tx('PUBLIC_VIDEO_LINK_THREADS_OPTIONAL_HTTPS')}</label>
    <Text type="url" value={v.videoUrl} onChange={set('videoUrl')} placeholder="https://…/video.mp4" />
    <p className="hint">{tx('THREADS_DOES_NOT_ACCEPT_LOCAL_FILES')}</p>
  </>;
}

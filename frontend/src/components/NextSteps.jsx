/* What to do with a finished video: post it, write its post text, make a cover, find parts worth a short. */
import { tx } from '../i18n/core.js';
import { useState } from 'react';
import { useApp } from '../state/AppContext.jsx';
import { responseError } from '../lib/api.js';
import { parseSrt, highlights, clock } from '../lib/highlights.js';
import { clipRange, toSec } from '../lib/segments.js';
import { perKey, suggestText } from '../lib/postText.js';

export default function NextSteps({ job }) {
  const { s, go, posting, patchDraft, setVideoPatch } = useApp();
  const [open, setOpen] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [parts, setParts] = useState([]);
  const url = name => `/api/jobs/${job.id}/files/${encodeURIComponent(name)}`;
  const post = extra => { patchDraft({ jobId: job.id, ...extra }); go('post'); };

  /* with no AI chosen the text is made from the subtitles on this machine; with one, it writes every platform's text in one request */
  const write = async () => {
    setError('');
    setBusy(true);
    try {
      const m = await suggestText(job.id, s);
      post({ title: m.title, description: m.description, per: m.platforms, perFor: perKey(m.title, m.description), lang: m.lang });
    } catch (e) { setError(e.message); }
    setBusy(false);
  };
  const suggest = async () => {
    setError(''); setOpen('parts');
    try {
      const r = await fetch(url(job.files.srt)), text = await r.text();
      if (!r.ok) throw responseError(r, text);
      const found = highlights(parseSrt(text));
      setParts(found);
      if (!found.length) setError(tx('VIDEO_TOO_SHORT_HAS_TOO_LITTLE'));
    } catch (e) { setError(e.message); }
  };
  /* subtitle times count from the start of the translated part: add it back to cut from the source */
  const use = part => {
    const offset = toSec((job.clip || '').split('-')[0]);
    setVideoPatch({ from: clock(offset + part.start), to: clock(offset + part.end), vertical: 'blur' });
    go('video');
  };

  return <div className="res" style={{ marginTop: 10 }}><b>{tx('CONTINUE')}</b>
    <div className="wf-bar" style={{ marginTop: 8, marginBottom: 0 }}>
      {posting && <button type="button" className="btn pri" id="next-post" onClick={() => post()}>{tx('POST_THIS_VIDEO')}</button>}
      {posting && job.files.srt && <button type="button" className="btn" id="next-ai" disabled={busy} onClick={write}>{busy ? tx('AI_IS_WRITING') : s.refine ? tx('AI_WRITES_TITLE_DESCRIPTION') : tx('SUGGEST_TITLE_DESCRIPTION_HASHTAGS')}</button>}
      <button type="button" className="btn" id="next-thumb" onClick={() => { patchDraft({ thumbJob: job.id }); go('thumbnail'); }}>{tx('COVER_IMAGE')}</button>
      {job.files.srt && <button type="button" className="btn" id="next-parts" onClick={suggest}>{tx('SUGGEST_SHORT_SEGMENTS')}</button>}
      {job.files.srt && <button type="button" className="btn" id="next-shorts" onClick={() => { patchDraft({ jobId: job.id }); go('shorts'); }}>{tx('SHORTS_CUT_INTO_CLIPS')}</button>}
    </div>
    {error && <p className="hint" role="alert" style={{ color: 'var(--err)' }}>{error}</p>}
    {open === 'parts' && parts.map(p => <div className="voice-item" key={p.start}>
      <div><b>{clock(p.start)} – {clock(p.end)}</b> <span className="hint">{p.text.slice(0, 90)}</span></div>
      <button type="button" className="pick use-part" onClick={() => use(p)}>{tx('CUT_SHORT_FROM_SEGMENT')}</button></div>)}
    {open === 'parts' && parts.length > 0 && <p className="hint">{tx('SUGGESTIONS_BASED_SPEECH_PACE_QUESTIONS_EXCLAMATIONS')}</p>}
  </div>;
}

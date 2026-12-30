/* Cắt clip ngắn: a finished job's timed lines give clip proposals (ArikoBot.Web/Shorts.cs); the user plays,
   adjusts and ticks them, then the server cuts them with ffmpeg as a job of its own. */
import { tx, named } from '../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api } from '../../lib/api.js';
import { subFields } from '../../lib/videoJob.js';
import { clock } from '../../lib/highlights.js';
import { useJobList } from '../home/useJobList.js';
import { useJob, JobStatus, JobFiles } from '../../components/job.jsx';
import { Card, Check, Field, Hint, Select, Wide } from '../../components/ui.jsx';

const LENGTHS = [['15-30', '15–30'], ['30-60', '30–60'], ['60-90', '60–90']];
const round = x => Math.round(x * 10) / 10;

export default function ShortsPage({ active }) {
  const { s, draft, patchDraft, style } = useApp();
  const { jobs } = useJobList(active);
  const ready = (jobs || []).filter(j => j.status === 'done' && j.files?.srt);
  const [id, setId] = useState('');
  const [length, setLength] = useState('30-60');
  const [keywords, setKeywords] = useState('');
  const [found, setFound] = useState(null); // {duration, sources, lines, clips}
  const [clips, setClips] = useState([]);   // {start, end, score, text, on, rank}
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [frame, setFrame] = useState('blur');
  const [captions, setCaptions] = useState(true);
  const [shareStyle, setShareStyle] = useState(false);   // opt-in: the clip burns the Video tab's .ass style instead of the big-caption look
  const [source, setSource] = useState('');
  const video = useRef(null), stopAt = useRef(0), asked = useRef(0); // asked: an answer for a job no longer chosen is dropped
  const made = useRef(0); // each clip's own number: a clip edited while the AI ranks is still the clip the AI ranked
  const make = useJob();

  // the job the result page sent here, else the newest one
  const chosen = id || (ready.some(j => j.id === draft.jobId) ? draft.jobId : ready[0]?.id || '');
  useEffect(() => setId(''), [draft.jobId]); // a new hand-over wins over an earlier pick
  useEffect(() => { asked.current++; setFound(null); setClips([]); setError(''); }, [chosen]);

  const propose = async () => {
    setError(''); setBusy(true); setId(chosen); // pinned: another job finishing must not swap the job under the clips being edited
    const [min, max] = length.split('-'), n = asked.current;
    try {
      const f = await api(`/api/shorts/${chosen}?min=${min}&max=${max}&keywords=${encodeURIComponent(keywords)}`);
      if (n !== asked.current) return;
      setFound(f); setSource(f.sources[0] || '');
      setClips(f.clips.map(c => ({ ...c, on: true, key: ++made.current })));
      if (!f.clips.length) setError(tx('SHORTS_NONE_FOUND'));
    } catch (e) { if (n === asked.current) setError(e.message); }
    finally { setBusy(false); }
  };
  const rank = async () => {
    setError(''); setBusy(true);
    const n = asked.current, sent = clips.map(c => c.key);
    try {
      const { order } = await api(`/api/shorts/${chosen}/rank`, { body: { provider: s.refine, url: s.rurl, model: s.rmodel, key: s.rkey, clips: clips.map(c => ({ start: c.start, end: c.end })) } });
      // the order goes onto the clips as they are now: times changed and clips added or ticked while the AI ranked are kept (added ones last)
      const place = new Map(order.map((k, i) => [sent[k], i]));
      if (n === asked.current) setClips(now => [...now.filter(c => place.has(c.key)).sort((a, b) => place.get(a.key) - place.get(b.key)).map(c => ({ ...c, rank: place.get(c.key) + 1 })),
        ...now.filter(c => !place.has(c.key))]);
    } catch (e) { if (n === asked.current) setError(e.message); }
    setBusy(false);
  };

  const lines = found?.lines || [];
  const edit = (i, patch) => setClips(clips.map((c, n) => n === i ? { ...c, ...patch, ...('on' in patch ? {} : { score: undefined }) } : c)); // a moved clip has no score
  // one sentence earlier or later: the nearest line start (for a start) or line end (for an end) past the value
  const snap = (value, key, dir) => {
    const marks = lines.map(l => l[key]).filter(t => dir < 0 ? t < value - 0.05 : t > value + 0.05);
    return marks.length ? (dir < 0 ? marks[marks.length - 1] : marks[0]) : value;
  };
  // the original of an excerpt job starts earlier than the subtitles: the player's time = the lines' time + offset
  const shift = source === 'original' ? +found?.offset || 0 : 0;
  const play = c => {
    const v = video.current;
    if (!v) return;
    stopAt.current = +c.end + shift; v.currentTime = +c.start + shift; v.play().catch(() => {});
  };
  const add = () => {
    const now = Math.max(0, (video.current?.currentTime || 0) - shift), min = +length.split('-')[0];
    const start = lines.find(l => l.start >= now - 0.05)?.start ?? now;
    const end = lines.find(l => l.end >= start + min)?.end ?? Math.min(found.duration, start + min);
    setClips([...clips, { start, end, text: lines.find(l => l.start === start)?.text || '', on: true, key: ++made.current }].sort((a, b) => a.start - b.start));
  };
  const picked = clips.filter(c => c.on);
  const useShared = captions && shareStyle;   // captions off hides the checkbox: a style nobody can see is nobody's business (V review M4-JS V1)
  const submit = () => make.run(() => api(`/api/shorts/${chosen}/make`, {
    body: { clips: picked.map(c => ({ start: +c.start, end: +c.end })), frame, captions, source, exportDir: s.exp || '',
      sub_share_style: useShared, ...(useShared ? { sub_style: subFields(style) } : {}) },
  }));

  if (jobs && !ready.length) return <Card title={tx('SHORTS')}><Hint>{tx('SHORTS_NEED_JOB')}</Hint></Card>;
  return <>
    <Card title={tx('SHORTS')}>
      <Hint>{tx('SHORTS_ABOUT')}</Hint>
      <div className="grid">
        <Field label={tx('SHORTS_FINISHED_JOB')}><Select id="shorts-job" translate="no" value={chosen} onChange={x => { setId(x); patchDraft({ jobId: x }); }} options={ready.map(j => [j.id, `${j.stem || j.id} (${j.tgt})`])} /></Field>
        <Field label={tx('SHORTS_LENGTH')}><Select id="shorts-length" value={length} onChange={setLength} options={LENGTHS.map(([v, t]) => [v, tx('SHORTS_N_SECONDS', t)])} /></Field>
      </div>
      <Field label={tx('SHORTS_KEYWORDS')}><input type="text" id="shorts-keywords" value={keywords} onChange={e => setKeywords(e.target.value)} /></Field>
      <div className="wf-bar" style={{ marginTop: 8 }}>
        <button type="button" className="btn pri" id="shorts-propose" disabled={!chosen || busy} onClick={propose}>{tx('SHORTS_PROPOSE')}</button>
        {s.refine && clips.length > 1 && <button type="button" className="btn" id="shorts-ai" disabled={busy} onClick={rank}>{tx('SHORTS_AI_PICK')}</button>}
      </div>
      {error && <p className="hint" role="alert" style={{ color: 'var(--err)' }}>{error}</p>}
      <Hint>{tx('SHORTS_SCORE_RULE')}</Hint>
    </Card>
    {found && <Card>
      {found.sources.length ? <video ref={video} controls preload="metadata" style={{ width: '100%', maxHeight: 360 }} src={`/api/shorts/${chosen}/video?source=${source || found.sources[0]}`}
        onTimeUpdate={e => { if (stopAt.current && e.target.currentTime >= stopAt.current) { e.target.pause(); stopAt.current = 0; } }} />
        : <Hint>{tx('SHORTS_NO_VIDEO')}</Hint>}
      <Wide label={tx('SHORTS')}><table className="lt"><tbody>
        <tr><th aria-label={tx('SHORTS_PICK')}></th><th>{tx('START')}</th><th>{tx('END')}</th><th aria-label={tx('DESCRIPTION')}></th><th aria-label={tx('ACTIONS')}></th></tr>
        {clips.map((c, i) => { const which = x => named(x, clock(+c.start) + ' – ' + clock(+c.end)); return <tr key={i} className="shorts-clip">
          <td><input type="checkbox" checked={c.on} aria-label={which(tx('SHORTS_PICK'))} onChange={e => edit(i, { on: e.target.checked })} /></td>
          {['start', 'end'].map(k => <td key={k} style={{ whiteSpace: 'nowrap' }}>
            <button type="button" className="pick" title={tx('SHORTS_EARLIER')} aria-label={which(tx(k === 'start' ? 'START' : 'END') + ' · ' + tx('SHORTS_EARLIER'))} onClick={() => edit(i, { [k]: snap(+c[k], k, -1) })}>‹</button>
            <input type="number" step="0.1" min="0" style={{ width: 80 }} aria-label={which(tx(k === 'start' ? 'START' : 'END'))} value={c[k]} onChange={e => edit(i, { [k]: e.target.value === '' ? '' : round(+e.target.value) })} />
            <button type="button" className="pick" title={tx('SHORTS_LATER')} aria-label={which(tx(k === 'start' ? 'START' : 'END') + ' · ' + tx('SHORTS_LATER'))} onClick={() => edit(i, { [k]: snap(+c[k], k, 1) })}>›</button></td>)}
          <td><b>{clock(+c.start)} – {clock(+c.end)}</b> · {tx('SHORTS_N_SECONDS', round(c.end - c.start))}
            {c.score !== undefined && <> · {tx('SHORTS_SCORE', c.score)}</>}{c.rank && <> · {tx('SHORTS_AI_RANK', c.rank)}</>}
            <br /><span className="hint" translate="no">{(lines.find(l => Math.abs(l.start - c.start) < 0.05)?.text || c.text || '').slice(0, 120)}</span></td>
          <td>{found.sources.length > 0 && <button type="button" className="pick" aria-label={`${tx('SHORTS_PLAY')} ${clock(+c.start)} – ${clock(+c.end)}`} onClick={() => play(c)}>{tx('SHORTS_PLAY')}</button>}</td>
        </tr>; })}
      </tbody></table></Wide>
      {found.sources.length > 0 && <button type="button" className="btn" id="shorts-add" onClick={add}>{tx('SHORTS_ADD_AT_PLAYER')}</button>}
    </Card>}
    {found?.sources.length > 0 && clips.length > 0 && <Card>
      <div className="grid">
        <Field label={tx('SHORTS_FRAME')}><Select id="shorts-frame" value={frame} onChange={setFrame} options={[['', tx('SHORTS_FRAME_KEEP')], ['crop', tx('SHORTS_FRAME_CROP')], ['blur', tx('SHORTS_FRAME_BLUR')]]} /></Field>
        {found.sources.length > 1 && <Field label={tx('SHORTS_SOURCE')}><Select id="shorts-source" value={source} onChange={setSource} options={found.sources.map(x => [x, x === 'result' ? tx('SHORTS_SOURCE_RESULT') : tx('SHORTS_SOURCE_ORIGINAL')])} /></Field>}
      </div>
      <Check checked={captions} onChange={setCaptions}>{tx('SHORTS_CAPTIONS')}</Check>
      {captions && <Check id="shorts-share-style" checked={shareStyle} onChange={setShareStyle}>{tx('SHORTS_USE_SHARED_STYLE')}</Check>}
      {captions && shareStyle && <Hint>{tx('SHORTS_SHARED_STYLE_HINT', [style.font || tx('SUB_FONT_AUTO'), Number.parseInt(style.size, 10) > 0 ? String(Number.parseInt(style.size, 10)) : tx('SUB_MARGIN_AUTO')].join(' · '))}</Hint>}
      {captions && source === 'result' && <Hint>{tx('SHORTS_RESULT_MAY_HAVE_SUBTITLES')}</Hint>}
      <button type="button" className="go" id="shorts-make" disabled={!picked.length || make.busy} onClick={submit}>{tx('SHORTS_MAKE', picked.length)}</button>
      <div className="result"><JobStatus state={make.state}>{j => <JobFiles job={j} />}</JobStatus></div>
    </Card>}
  </>;
}

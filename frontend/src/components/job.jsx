/* Sending a job, following it, and showing what it produced. */
import { tx, fromServer } from '../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { api, responseError, sleep, toForm } from '../lib/api.js';
import { useApp } from '../state/AppContext.jsx';
import { splitRow, mergeRows, wavSeconds, badRow } from '../lib/segments.js';
import { subPreviewStyle } from '../lib/videoJob.js';
import Waveform from './Waveform.jsx';
import Progress from './Progress.jsx';
import NextSteps from './NextSteps.jsx';
import Mascot from './Mascot.jsx';

export const LABELS = { video: tx('HM_KIND_VIDEO'),wav: tx('WAV_AUDIO'), srt: tx('SRT_SUBTITLES'), vtt: tx('VTT_SUBTITLES'), ass: tx('ASS_SUBTITLES'), txt: tx('TRANSCRIPT_TXT'), bi_srt: tx('BILINGUAL_SRT'), bi_vtt: tx('BILINGUAL_VTT'), bi_ass: tx('BILINGUAL_ASS'), bi_txt: tx('BILINGUAL_TXT'), cbz: tx('DOWNLOAD_COMIC_CBZ'), json: tx('JSON_TO_EDIT'), csv: tx('CSV_TABLE') };
export const fileUrl = (id, name) => `/api/jobs/${id}/files/${encodeURIComponent(name)}`;
// cancel=true: a job that ended since the list was read is kept (409), never deleted
export const cancelJob = id => api('/api/jobs/' + id + '?cancel=true', { method: 'DELETE' }).catch(e => e.status === 409 || alert(e.message));

/* run(() => request that returns {id}) -> follows the job until it finishes and returns it (or null) */
/* said on window when a page has just started a job: whatever lists jobs asks the server now instead of at its next poll */
export const JOB_STARTED = 'vt-job-started';
export function useJob() {
  const [state, setState] = useState(null); // {sending} | {job} | {error}
  const alive = useRef(true);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);
  const run = useCallback(async request => {
    setState({ sending: true });
    try {
      const { id } = await request();
      window.dispatchEvent(new Event(JOB_STARTED)); // the top bar and the job lists look at once
      for (let failed = 0; ;) {
        await sleep(1500);
        if (!alive.current) return null;
        let job;
        // the job goes on while one status request fails (sleep, a busy server): give up after half a minute of them
        try { job = await api('/api/jobs/' + id); failed = 0; } catch (e) { if (e.status === 404 || ++failed >= 20) throw e; continue; }
        setState({ job });
        if (job.status === 'done') return job;
        if (job.status === 'error') { setState({ error: fromServer(job.errorCode, job.errorArgs, job.error) }); return null; }
      }
    } catch (e) { setState({ error: e.message }); return null; }
  }, []);
  const busy = !!state && (state.sending || (state.job && state.job.status !== 'done'));
  return { state, run, busy, fail: error => setState({ error, plain: true }), clear: () => setState(null) };
}

/* progress or error; the caller renders what comes after "done" */
export function JobStatus({ state, children, motion = 'working' }) {
  if (!state) return null;
  if (state.error) return <div className="res err" role="alert">{!state.plain && <Mascot className="aside" motion="error" size={36} />}{state.plain ? '' : tx('ERROR') + ' '}{state.error}</div>;
  if (state.sending) return <div className="res" role="status">{tx('SENDING')}</div>;
  const j = state.job;
  if (j.status !== 'done') return <div className="res job-run"><Mascot motion={motion} size={44} /><div><Progress job={j} /></div><button type="button" className="pick" onClick={() => cancelJob(j.id)}>{tx('CANCEL')}</button></div>;
  return children?.(j) ?? null;
}

export function JobFiles({ job }) {
  const F = job.files || {};
  return <div className="res ok"><Mascot className="aside" motion="success" size={40} />{tx('DONE', F.video && <video controls src={fileUrl(job.id, F.video)} />, F.wav && <audio controls src={fileUrl(job.id, F.wav)} style={{ width: '100%', margin: '8px 0' }} />, <div className="files">{Object.entries(F).map(([k, n]) => <a key={k} href={fileUrl(job.id, n)} download>{LABELS[k] || k}</a>)}</div>, job.exported?.length > 0 && <p className="hint">{tx('EXPORTED_TO_COMPUTER', job.exported.map(p => <span key={p}><br />{p}</span>))}</p>)}{job.note && <p className="hint" role="status">{tx('NOTE', fromServer(null, null, job.note))}</p>}</div>;
}

/* the full result area of the video / comic / script / workflow tabs */
export function JobResult({ state, extra }) {
  return <div className="result"><JobStatus state={state}>{job => <>
    <JobFiles job={job} />
    {job.files?.json?.endsWith('.segments.json') && <ReviewPanel job={job} />}
    {job.files?.video && <NextSteps job={job} />}
    {extra?.(job)}
  </>}</JobStatus></div>;
}

/* review-first: edit the translated lines, then render the video from them */
export function ReviewPanel({ job }) {
  const { style } = useApp();
  const [rows, setRows] = useState(null);
  const [now, setNow] = useState(0);
  // the drawn caption scales with the box the video really has (a narrow window is not 640px wide)
  const [frame, setFrame] = useState({ width: 640, height: 360 });
  const hasRows = rows !== null;
  useEffect(() => {
    const v = video.current;
    if (!v) return;
    const ro = new ResizeObserver(() => { if (v.clientWidth > 0 && v.clientHeight > 0) setFrame({ width: v.clientWidth, height: v.clientHeight }); });
    ro.observe(v);
    return () => ro.disconnect();
  }, [hasRows]); // the player mounts once the lines are there; a line edit does not re-attach the observer
  const video = useRef(null);
  const peaks = useRef([]);
  const offset = useRef(0); // the preview plays the whole source; lines are timed from the start of the translated part
  const render = useJob();
  const saved = 'vt-draft-' + job.id; // unfinished edits survive a reload or a restart of the app
  const [heard, setHeard] = useState({}); // row -> note about the spoken line
  const player = useRef(null); // held: an unreferenced Audio may be collected before it reports its length
  useEffect(() => {
    api(fileUrl(job.id, job.files.json)).then(d => {
      offset.current = d.offset || 0; peaks.current = d.peaks || [];
      let kept; try { kept = JSON.parse(localStorage.getItem(saved)); } catch { /* damaged storage */ }
      setRows(Array.isArray(kept) ? kept : d.segments.map(x => ({ start: x.start.toFixed(2), end: x.end.toFixed(2), source: x.source, text: x.text })));
    }).catch(e => alert(e.message));
  }, [job.id, job.files.json, saved]);
  useEffect(() => {
    if (!rows) return;
    const keep = () => localStorage.setItem(saved, JSON.stringify(rows));
    try { keep(); } catch {
      // storage is full: the drafts of other videos make room for this one (a blocked storage throws here too)
      try { Object.keys(localStorage).filter(k => k.startsWith('vt-draft-') && k !== saved).forEach(k => localStorage.removeItem(k)); } catch { /* blocked */ }
      try { keep(); } catch { /* still full: the edits live until the page closes */ }
    }
  }, [rows, saved]);

  // closing the draft ends the line being read
  useEffect(() => () => { if (player.current) { player.current.pause(); URL.revokeObjectURL(player.current.src); } }, []);

  /* read one line with the dubbing voice and say whether it fits its slot */
  const say = async (i, row) => {
    const note = text => setHeard(h => ({ ...h, [i]: text }));
    note(tx('READING'));
    try {
      const r = await fetch(`/api/jobs/${job.id}/say`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ text: row.text }) });
      if (!r.ok) throw responseError(r, await r.text());
      const blob = await r.blob(), slot = parseFloat(row.end) - parseFloat(row.start);
      player.current?.pause();
      if (player.current) URL.revokeObjectURL(player.current.src);
      const audio = player.current = new Audio(URL.createObjectURL(blob));
      const seconds = wavSeconds(await blob.arrayBuffer());
      note(`${seconds.toFixed(1)}s / ${slot.toFixed(1)}s${seconds > slot * 1.3 ? ' ' + tx('LONG_WILL_BE_READ_FAST') : ''}`);
      audio.play().catch(() => {});
    } catch (e) { note(e.message); }
  };
  if (!rows) return null;
  const edit = (i, k, v) => setRows(rows.map((r, n) => n === i ? { ...r, [k]: v } : r));
  const caption = rows.find(r => now >= parseFloat(r.start) && now < parseFloat(r.end))?.text || '';
  const pv = subPreviewStyle(style, frame);
  const submit = () => {
    const bad = badRow(rows);
    if (bad >= 0) return render.fail(tx('LINE_TIME_MUST_BE_SECONDS_START_BEFORE_END', bad + 1));
    return render.run(() => api(`/api/jobs/${job.id}/render`, { body: { segments: rows.map(r => ({ ...r, start: parseFloat(r.start), end: parseFloat(r.end) })) } }));
  };
  return <>
    <div className="res"><b>{tx('EDIT_SUBTITLES_THEN_EXPORT_VIDEO')}</b>
      <p className="hint">{tx('EDIT_TRANSLATION_TIMESTAMPS_SECONDS_LEAVE_TRANSLATION')}</p>
      <div className="pv"><video ref={video} controls preload="metadata" src={`/api/jobs/${job.id}/source`} onTimeUpdate={e => setNow(e.target.currentTime - offset.current)} onLoadedMetadata={e => { e.target.currentTime = offset.current; const v = e.target; if (v.clientWidth > 0 && v.clientHeight > 0) setFrame({ width: v.clientWidth, height: v.clientHeight }); }} />
        <div className="cap" style={pv.cap}><span style={pv.span}>{caption}</span></div></div>
      <p className="hint">{tx('PREVIEW_BROWSER_SIMULATION_POSITION_FONT_SIZE')}</p>
      {peaks.current.length > 0 && <Waveform peaks={peaks.current} rows={rows} now={now} onSeek={t => { setNow(t); if (video.current) video.current.currentTime = offset.current + t; }} />}
      <table className="lt rv"><tbody><tr><th>{tx('START')}</th><th>{tx('END')}</th><th>{tx('ORIGINAL_TEXT')}</th><th>{tx('TRANSLATION')}</th><th></th></tr>
        {rows.map((r, i) => <tr key={i} onFocus={() => { if (video.current) video.current.currentTime = offset.current + parseFloat(r.start) + 0.01; }}>
          <td><input type="text" aria-label={tx('START')} value={r.start} onChange={e => edit(i, 'start', e.target.value)} /></td>
          <td><input type="text" aria-label={tx('END')} value={r.end} onChange={e => edit(i, 'end', e.target.value)} /></td>
          <td className="o" translate="no">{r.source}</td>
          <td><textarea rows="2" aria-label={tx('TRANSLATION')} value={r.text} onChange={e => edit(i, 'text', e.target.value)} /></td>
          <td><button type="button" className="pick split" title={tx('SPLIT_AT_PLAYBACK_POSITION_MID_LINE')} onClick={() => { setHeard({}); setRows(splitRow(rows, i, now)); }}>{tx('SPLIT')}</button>
            <button type="button" className="pick merge" title={tx('MERGE_WITH_THE_LINE_BELOW')} disabled={i === rows.length - 1} onClick={() => { setHeard({}); setRows(mergeRows(rows, i)); }}>{tx('MERGE')}</button>
            {job.dub && <><br /><button type="button" className="pick say" disabled={!r.text.trim()} onClick={() => say(i, r)}>{tx('LISTEN')}</button> <span className="hint">{heard[i]}</span></>}</td></tr>)}
      </tbody></table>
      <button type="button" className="go" id="renderbtn" disabled={render.busy} onClick={submit}>{tx('EXPORT_VIDEO_FROM_EDITED_VERSION')}</button></div>
    <div id="render-out"><JobStatus state={render.state}>{j => <><JobFiles job={j} />{j.files?.video && <NextSteps job={j} />}</>}</JobStatus></div>
  </>;
}

export const postForm = (url, obj) => api(url, { body: obj instanceof FormData ? obj : toForm(obj) });

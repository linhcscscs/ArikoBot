/* Video translation & subtitling page: uses useJobRunner + usePrefsField + VideoSheetRows. */
import { tx, named, along, sentence, sentences } from '../../i18n/core.js';
import { useEffect, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api, toForm } from '../../lib/api.js';
import { jobFields, loadLast, settingsOf } from '../../lib/videoJob.js';
import { clipRange } from '../../lib/segments.js';
import { useJobRunner } from '../../hooks/useJobRunner.js';
import { usePrefsField } from '../../hooks/usePrefsField.js';
import { Button, Msg } from '../../components/ui.jsx';
import { JobResult } from '../../components/job.jsx';
import { takeSource } from '../home/handoff.js';
import PresetBar from './video/PresetBar.jsx';
import VideoSheetRows from './video/VideoSheetRows.jsx';
import './video/ticket.css';

export default function VideoPage() {
  const app = useApp();
  const { setup, style, go, videoPatch, setVideoPatch } = app;
  const [v, setV] = usePrefsField('vt-video', loadLast, { parse: () => loadLast(), serialize: val => JSON.stringify(settingsOf(val)) });
  const [files, setFiles] = useState([]);
  const [voiceFiles, setVoiceFiles] = useState([]);
  const [batch, setBatch] = useState(null);
  const [open, setOpen] = useState(() => new Set([1]));
  const [bad, setBad] = useState(null);
  const [est, setEst] = useState(null);
  const job = useJobRunner('/api/jobs');

  const set = k => value => setV(old => ({ ...old, [k]: typeof value === 'function' ? value(old[k]) : value }));
  const toggle = n => setOpen(old => { const s = new Set(old); s.has(n) ? s.delete(n) : s.add(n); return s; });

  useEffect(() => {
    if (!videoPatch) return;
    if (!job.busy) job.reset();
    setV(old => ({ ...old, ...videoPatch }));
    setVideoPatch(null);
  }, [videoPatch, setVideoPatch]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const s = app.tab === 'video' && takeSource();
    if (s?.files?.length) { if (!job.busy) job.reset(); setFiles(s.files); set('srcMode')('file'); }
  }, [app.tab]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => setBad(null), [v, files]);

  const f0 = v.srcMode === 'file' && files.length === 1 && !v.from.trim() && !v.to.trim() ? files[0] : null;
  useEffect(() => {
    setEst(null);
    if (!f0) return;
    let live = true;
    const el = document.createElement('video'), url = URL.createObjectURL(f0);
    el.preload = 'metadata';
    el.onloadedmetadata = () => {
      const minutes = el.duration / 60;
      if (!(minutes > 0) || !isFinite(minutes)) return;
      api(`/api/estimate?minutes=${minutes}&model=${encodeURIComponent(v.model)}&dub=${!!v.dub}&tts=${encodeURIComponent(v.tts)}&ocr=${!!v.ocr}`)
        .then(r => live && setEst({ seconds: r.seconds })).catch(() => {});
    };
    el.src = url;
    return () => { live = false; URL.revokeObjectURL(url); };
  }, [f0, v.model, v.dub, v.tts, v.ocr]);
  useEffect(() => { if (bad) document.querySelector(bad.at)?.focus(); }, [bad]);

  const invalid = (row, at, text) => { setOpen(old => new Set(old).add(row)); setBad({ row, at, text }); };

  const submit = async (e, trial = false) => {
    e.preventDefault();
    setBatch(null);
    setBad(null);
    if (!v.text && !v.sub && !v.dub && !v.ocr && !v.vertical) return invalid(3, '#v-text', tx('CHOOSE_AT_LEAST_ONE_FEATURE'));
    if (!app.s.refine && (v.asr_engine === 'api' || v.translate_engine === 'ai')) return invalid(2, v.asr_engine === 'api' ? '#v-asr' : '#v-mt', tx('AI_ENGINE_NEEDS_PROVIDER'));
    if (!app.s.refine && v.dub && v.tts === 'api') return invalid(3, '#v-text', tx('AI_ENGINE_NEEDS_PROVIDER'));
    if (v.asr_engine === 'api' && !v.src) return invalid(2, '#v-src', tx('AI_STT_NEEDS_SOURCE_LANGUAGE'));
    const body = { ...jobFields(v, style, app), clip: clipRange(v.from, v.to, trial) };
    if (v.srcMode === 'link') {
      if (!v.url.trim()) return invalid(1, '#vurl', tx('PASTE_VIDEO_LINK'));
      return job.run(() => api('/api/jobs/url', { body: { ...body, url: v.url.trim(), src: body.src || null, voice: body.voice || null } }));
    }
    if (v.srcMode === 'local' ? !v.local.trim() : !files.length) return invalid(1, v.srcMode === 'local' ? '#vlocal' : '#vfile', tx('CHOOSE_A_VIDEO_FILE'));
    const form = file => {
      const fd = toForm(body);
      if (v.srcMode === 'local') fd.set('local_path', v.local.trim()); else fd.set('file', file);
      voiceFiles.forEach(f => fd.append('voice_files', f));
      return fd;
    };
    if (v.srcMode === 'local' || files.length === 1) return job.start(form(files[0]));
    if (v.review) return invalid(5, '#review', tx('EDIT_BEFORE_EXPORT_WORKS_ONLY_ONE'));
    job.reset();
    const fails = [];
    for (const [i, f] of files.entries()) {
      setBatch({ sending: tx('SENDING_2', i + 1, files.length, f.name) });
      try { await api('/api/jobs', { body: form(f) }); } catch (er) { fails.push(named(f.name, er.message)); }
    }
    setBatch({ ok: !fails.length, text: tx('QUEUED_FILES', files.length - fails.length, files.length, fails.join(' | ')) });
    if (!fails.length && !app.hidden.includes('history')) go('history');
  };

  const source = { file: files.length > 1 ? tx('SHEET_N_FILES', files.length) : files[0]?.name || tx('SHEET_NO_FILE_YET'), link: v.url.trim() || tx('SHEET_NO_LINK_YET'), local: v.local.trim() || tx('SHEET_NO_PATH_YET') }[v.srcMode];
  const clip = v.from.trim() || v.to.trim() ? tx('SHEET_CLIP', v.from.trim() || '0:00', v.to.trim() || tx('SHEET_TO_END')) : tx('SHEET_WHOLE_VIDEO');
  const shown = !!job.state && !job.state.plain;
  const waiting = !setup.ready || job.busy || !!batch?.sending;

  return <div className="vt-ticket">
    <PresetBar v={v} setV={setV} />
    {shown && <div className="vt-job">
      <JobResult state={job.state} />
      {!job.busy && <div className="actions"><Button onClick={job.reset}>{tx(job.state.error ? 'SHEET_EDIT_SETTINGS' : 'SHEET_ANOTHER_VIDEO')}</Button></div>}
    </div>}
    <form id="fv" onSubmit={submit}>
      <VideoSheetRows v={v} set={set} files={files} setFiles={setFiles} setVoiceFiles={setVoiceFiles}
        open={open} toggle={toggle} bad={bad} source={source} clip={clip} hidden={shown} />
      {batch && !batch.sending && <div className="result"><Msg msg={batch} /></div>}
      <div className="vt-runbar" hidden={shown}>
        <p aria-live="polite" title={typeof (batch?.sending) === 'string' ? batch.sending : undefined}>{batch?.sending || sentences(sentence(along(<b>{tx('SHEET_RUNS_HERE')}</b>, clip, files.length > 1 && v.srcMode === 'file' && tx('SHEET_N_FILES', files.length))),
          !setup.ready && setup.message, est && sentence(est.seconds == null ? tx('ESTIMATE_NONE') : tx('ESTIMATE_ABOUT', Math.max(1, Math.round(est.seconds / 60)))))}</p>
        <Button id="trial" disabled={waiting} onClick={e => submit(e, true)}>{tx('PREVIEW_30_SECONDS')}</Button>
        <Button variant="primary" type="submit" id="go-v" disabled={waiting}>{tx('START_TRANSLATING')}</Button>
      </div>
    </form>
  </div>;
}

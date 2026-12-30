/* Product video: pictures (uploaded or taken from a product page) + selling text -> short video, made on this machine. */
import { tx } from '../../i18n/core.js';
import { useEffect, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api } from '../../lib/api.js';
import { LANGS } from '../../lib/langs.js';
import { Card, Field, Select, Text, Area, Hint, withCurrent } from '../../components/ui.jsx';
import { useJob, JobResult } from '../../components/job.jsx';

const MAX = 12;
// two columns at most: a third one leaves the format list too narrow for its longest choice ("Vertical 9:16 (TikTok, Reels, Shorts)")
const WIDE = { gridTemplateColumns: 'repeat(auto-fit,minmax(min(260px,100%),1fr))' };
const thumb = { width: 96, height: 96, objectFit: 'cover', borderRadius: 8, border: '1px solid var(--line)', display: 'block' };

export default function ProductVideoPage({ active }) {
  const { setup, voices, refreshVoices } = useApp();
  const [pics, setPics] = useState([]); // [{ file, src }]
  const [v, setV] = useState({ link: '', title: '', text: '', voice: '', lang: 'vi', format: '9:16', seconds: '3' });
  const [music, setMusic] = useState(null);
  const [finding, setFinding] = useState(false);
  const [note, setNote] = useState('');
  const job = useJob();
  const set = k => value => setV(o => ({ ...o, [k]: value }));
  useEffect(() => { if (active) refreshVoices(); }, [active, refreshVoices]);
  useEffect(() => () => pics.forEach(p => URL.revokeObjectURL(p.src)), []); // eslint-disable-line react-hooks/exhaustive-deps

  const add = files => setPics(old => [...old, ...files.slice(0, MAX - old.length).map(file => ({ file, src: URL.createObjectURL(file) }))]);
  const remove = i => setPics(old => { URL.revokeObjectURL(old[i].src); return old.filter((_, n) => n !== i); });
  const left = i => setPics(old => i ? [...old.slice(0, i - 1), old[i], old[i - 1], ...old.slice(i + 1)] : old);

  /* the server reads the page (no internal addresses) and sends its pictures back; they join the list like uploads */
  const fromPage = async () => {
    setNote(''); setFinding(true);
    try {
      const r = await api('/api/product-videos/page', { body: { url: v.link.trim() } });
      const files = await Promise.all(r.images.map(async (x, i) => { const b = await (await fetch(x.data)).blob(); return new File([b], `web-${i + 1}.${b.type.split('/')[1]}`, { type: b.type }); }));
      add(files);
      setV(o => ({ ...o, title: o.title || r.title || '', text: o.text || [r.description, r.price && tx('PRICE') + ' ' + r.price].filter(Boolean).join('\n') }));
      setNote(tx('PICTURES_FOUND_ON_PAGE', r.images.length));
    } catch (e) { setNote(e.message); }
    setFinding(false);
  };

  const options = [['', tx('NO_VOICE_TEXT_ONLY')], ['sapi', 'Windows (SAPI)'], ...voices.piper.map(x => ['piper:' + x.name, 'Piper · ' + (x.label || x.name)])];
  const submit = e => {
    e.preventDefault();
    if (pics.length < 2) return job.fail(tx('ADD_2_12_PICTURES', 2, MAX));
    const [tts, voice] = v.voice.split(/:(.*)/s);
    const f = new FormData();
    pics.forEach(p => f.append('pictures', p.file, p.file.name));
    if (music) f.append('music', music, music.name);
    Object.entries({ title: v.title, text: v.text, format: v.format, seconds: v.seconds.trim().replace(',', '.'), tts: tts || '', voice: voice || '', lang: v.lang }).forEach(([k, x]) => f.append(k, x));
    job.run(() => api('/api/product-videos', { body: f }));
  };

  return <>
    {/* Enter in a one-line box must not start making the video: in the link box it reads the page, elsewhere nothing */}
    <form id="pv" onSubmit={submit} onKeyDown={e => {
      if (e.key !== 'Enter' || e.target.tagName !== 'INPUT') return;
      e.preventDefault();
      if (e.target.id === 'pv-link' && v.link.trim() && !finding && pics.length < MAX) fromPage();
    }}>
      <Card title={tx('PRODUCT_PICTURES')}>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8 }} id="pv-pics">
          {pics.map((p, i) => <div key={p.src} style={{ position: 'relative' }}>
            <img src={p.src} alt={tx('PICTURE_N', i + 1)} style={thumb} />
            <div style={{ display: 'flex', gap: 4, marginTop: 4 }}>
              <button type="button" className="pick" disabled={!i} title={tx('MOVE_EARLIER')} aria-label={tx('MOVE_EARLIER') + ' · ' + tx('PICTURE_N', i + 1)} onClick={() => left(i)}>←</button>
              <button type="button" className="pick" title={tx('REMOVE_PICTURE')} aria-label={tx('REMOVE_PICTURE') + ' · ' + tx('PICTURE_N', i + 1)} onClick={() => remove(i)}>×</button>
            </div>
          </div>)}
        </div>
        <Field label={tx('ADD_PICTURES_FROM_COMPUTER')}><input type="file" id="pv-files" accept="image/*" multiple disabled={pics.length >= MAX} onChange={e => { add([...e.target.files]); e.target.value = ''; }} /></Field>
        <div>{/* not Field: its label would name the row, not the box */}
          <label className="f" htmlFor="pv-link">{tx('OR_PASTE_PRODUCT_PAGE_LINK')}</label>
          <div className="pathrow"><input type="text" id="pv-link" value={v.link} placeholder="https://…" onChange={e => set('link')(e.target.value)} />
            <button type="button" className="pick" id="pv-find" disabled={finding || !v.link.trim() || pics.length >= MAX} onClick={fromPage}>{finding ? tx('READING') : tx('GET_PICTURES')}</button></div>
        </div>
        {note && <p className="hint" role="status">{note}</p>}
        <Hint>{tx('PRODUCT_PICTURES_HINT', 2, MAX)}</Hint>
      </Card>
      <Card title={tx('SELLING_TEXT')}>
        <Field label={tx('TITLE')}><Text id="pv-title" value={v.title} maxLength={200} onChange={set('title')} /></Field>
        <Field label={tx('SHORT_LINES_ONE_PER_PICTURE')}><Area id="pv-text" rows="6" value={v.text} onChange={set('text')} placeholder={tx('PRODUCT_TEXT_PLACEHOLDER')} /></Field>
        <Hint>{tx('PRODUCT_TEXT_HINT')}</Hint>
      </Card>
      <Card title={tx('VOICE_AND_MUSIC')}>
        <div className="grid" style={WIDE}>
          <Field label={tx('VOICE')}><Select id="pv-voice" value={v.voice} onChange={set('voice')} options={withCurrent(options, v.voice)} /></Field>
          {v.voice && <Field label={tx('READING_LANGUAGE')}><Select value={v.lang} onChange={set('lang')} options={LANGS} /></Field>}
          {!v.voice && <Field label={tx('SECONDS_PER_PICTURE')}><Text value={v.seconds} inputMode="decimal" onChange={set('seconds')} /></Field>}
          <Field label={tx('FORMAT')}><Select id="pv-format" value={v.format} onChange={set('format')} options={[['9:16', tx('VERTICAL_9_16')], ['1:1', tx('SQUARE_1_1')], ['16:9', tx('LANDSCAPE_16_9')]]} /></Field>
        </div>
        <Field label={tx('BACKGROUND_MUSIC_OPTIONAL')}><input type="file" id="pv-music" accept=".mp3,.wav,.m4a,.aac,.ogg,.flac" onChange={e => setMusic(e.target.files[0] || null)} /></Field>
        <Hint>{tx('VOICE_MUSIC_HINT')}</Hint>
      </Card>
      <button className="go" id="pv-go" disabled={!setup.ready || job.busy}>{tx('CREATE_VIDEO')}</button>
    </form>
    <JobResult state={job.state} />
  </>;
}

import { tx } from '../../i18n/core.js';
import { needs, needsEasyOcr } from '../../lib/needs.js';
import { useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api, toForm } from '../../lib/api.js';
import { LANGS, COMIC_LANGS } from '../../lib/langs.js';
import { Card, Field, Select, PathInput, NameField } from '../../components/ui.jsx';
import { useJob, JobResult, fileUrl } from '../../components/job.jsx';
import { NeedNote } from '../../components/NeedGate.jsx';
import { AiSends, TRANSLATE_ENGINES } from './video/AiEngine.jsx';

const WIDE = { gridTemplateColumns: 'repeat(auto-fit,minmax(min(300px,100%),1fr))' }; // room for the longest choice of each box

const KINDS = [
  ['comic', tx('COMICS_MANGA'), tx('GROUPS_TEXT_BY_SPEECH_BUBBLE_READS')],
  ['photo', tx('ORDINARY_PICTURE_SIGNS_POSTERS_PACKAGING'), tx('KEEPS_ORIGINAL_TEXT_COLOUR_PLACES_TRANSLATION')],
  ['document', tx('DOCUMENT_SCREENSHOT'), tx('TRANSLATED_PARAGRAPH_BY_PARAGRAPH_LEFT_ALIGNED')],
];

export default function ComicPage() {
  const { setup, common, s } = useApp();
  const [v, setV] = useState({ kind: 'comic', local: '', src: 'ja', tgt: 'vi', ocr_engine: 'auto', clean: 'auto', outName: '', translate_engine: 'local' });
  const [files, setFiles] = useState([]);
  const [comic, setComic] = useState(null); // the translate job whose pages/JSON the edit loop re-uses
  const [edits, setEdits] = useState(null);
  const job = useJob();
  const set = k => value => setV(old => ({ ...old, [k]: value }));
  const keep = done => { if (done?.files?.json) setComic({ id: done.id, json: done.files.json }); };

  const submit = async e => {
    e.preventDefault();
    const local = v.local.trim();
    if (!files.length && !local) return job.fail(tx('CHOOSE_IMAGES_ZIP_CBZ_FILE'));
    if (!s.refine && (v.ocr_engine === 'ai' || v.translate_engine === 'ai')) return job.fail(tx('AI_ENGINE_NEEDS_PROVIDER')); // the server refuses it too, but only after the upload
    const fd = toForm({ kind: v.kind, src: v.src, tgt: v.tgt, ocr_engine: v.ocr_engine, clean: v.clean, translate_engine: v.translate_engine, ...common(), ...(v.outName ? { export_name: v.outName } : {}) });
    if (local) fd.set('local_path', local); else files.forEach(f => fd.append('files', f));
    keep(await job.run(() => api('/api/comics', { body: fd })));
  };
  const apply = async () => {
    if (!edits || !comic) return;
    const fd = toForm({ edits, clean: v.clean, accents: s.accents, export_dir: s.exp, export_name: v.outName || s.name });
    keep(await job.run(() => api(`/api/comics/${comic.id}/apply`, { body: fd })));
  };

  return <>
    <form id="fc" onSubmit={submit}>
      <Card title={tx('IMAGE_TYPE')}>
        <Select id="c-kind" aria-label={tx('IMAGE_TYPE')} value={v.kind} options={KINDS.map(k => [k[0], k[1]])}
          onChange={kind => setV(old => ({ ...old, kind, src: kind === 'comic' ? 'ja' : 'en' }))} />
        <p className="hint">{KINDS.find(k => k[0] === v.kind)[2]}</p>
      </Card>
      <Card title={tx('IMAGES_TO_TRANSLATE')}>
        <input type="file" id="cfiles" aria-label={tx('IMAGES_TO_TRANSLATE')} multiple accept="image/*,.zip,.cbz" onChange={e => setFiles([...e.target.files])} />
        <p className="hint">{tx('CHOOSE_ONE_MORE_IMAGES_ORDERED_BY')}</p>
        <label className="f" htmlFor="clocal">{tx('USE_FOLDER_CBZ_ZIP_ALREADY_MACHINE')}</label>
        <PathInput id="clocal" value={v.local} onChange={set('local')} placeholder={tx('EXAMPLE_COMIC_FOLDER')} pick={[['folder', tx('FOLDER_2')], ['file', tx('FILE_ELLIPSIS')]]} />
      </Card>
      <Card title={tx('LANGUAGE')}><div className="grid">
        <Field label={tx('LANGUAGE_IN_THE_IMAGE')}><Select value={v.src} onChange={set('src')} options={COMIC_LANGS} /></Field>
        <Field label={tx('TRANSLATE_TO')}><Select value={v.tgt} onChange={set('tgt')} options={LANGS} /></Field>
      </div></Card>
      <Card title={tx('QUALITY')}>
        <div className="grid" style={WIDE}>
          {v.kind === 'comic' && <Field label={tx('TEXT_READING_OCR')}><Select value={v.ocr_engine} onChange={set('ocr_engine')} options={[['auto', tx('AUTO_SELECT_MANGA_OCR_JAPANESE')], ['manga-ocr', tx('MANGA_OCR_MOST_ACCURATE_MANGA')], ['easyocr', 'EasyOCR'], ['ai', tx('OCR_ENGINE_AI')]]} /></Field>}
          <Field label={tx('TRANSLATE_ENGINE')}><Select id="c-mt" value={v.translate_engine} onChange={set('translate_engine')} options={TRANSLATE_ENGINES()} /></Field>
          <Field label={tx('REMOVE_OLD_TEXT')}><Select value={v.clean} onChange={x => x === 'lama' ? needs('lama', () => set('clean')(x)) : set('clean')(x)} options={[['auto', tx('AUTO_SELECT_LAMA_IF_AVAILABLE')], ['lama', tx('LAMA_AI_CLEAN_PRESERVES_LINE_ART')], ['cv2', tx('OPENCV_FAST')]]} /></Field>
        </div>
        <NeedNote id="lama" />{needsEasyOcr(v.src, v.ocr_engine) && <NeedNote id="ocr" />}
        {v.kind === 'comic' && v.src === 'ja' && v.ocr_engine !== 'easyocr' && v.ocr_engine !== 'ai' && <NeedNote id="manga" />}
        {v.ocr_engine === 'ai' && <AiSends what={tx('AI_SENDS_IMAGE_CROPS')} />}
        {v.translate_engine === 'ai' && <><AiSends what={tx('AI_SENDS_IMAGE_TEXT')} /><p className="hint">{tx('AI_TRANSLATE_REPLACES_REFINE')}</p></>}
        <p className="hint">{tx('TIP_SWITCH_AI_WORDING_IMPROVEMENT_TAB', <b>{tx('SY_TRANSLATION')}</b>)}</p>
      </Card>
      <NameField id="c-name" value={v.outName} onChange={set('outName')} />
      <button className="go" id="go-c" disabled={!setup.ready || job.busy}>{tx('IMAGE_TRANSLATION')}</button>
    </form>
    <JobResult state={job.state} />
    {comic && !job.busy && <div className="res" style={{ marginTop: 12 }}><b>{tx('EDIT_TEXT_ON_TRANSLATED_PAGES')}</b>
      <p className="hint">{tx('N_1_EDIT_EACH_REGION_CAN_CHANGE', <a href={fileUrl(comic.id, comic.json)} download style={{ color: 'var(--accent)' }}>{tx('DOWNLOAD_JSON')}</a>, <code>text</code>, <code>bbox</code>, <code>erase:false</code>, <br />)}</p>
      <input type="file" id="editjson" accept=".json,application/json" onChange={e => setEdits(e.target.files[0])} />
      <div style={{ height: 10 }} />
      <button type="button" className="go" id="applybtn" disabled={!edits} onClick={apply}>{tx('APPLY_EDITED_JSON')}</button></div>}
  </>;
}

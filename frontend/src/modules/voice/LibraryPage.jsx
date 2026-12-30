/* Public Piper voices (browse / listen / download) and the voices installed on this machine. */
import { tx, fromServer, named } from '../../i18n/core.js';
import { useAsyncList } from '../../hooks/useAsyncList.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api, sleep } from '../../lib/api.js';
import { Button, Card, DataTable, Empty, ErrorBanner, Field, Select, StatusBadge, Text } from '../../components/ui.jsx';
import { I, Icon } from '../../shell/Icon.jsx';
import Tabs from '../../components/Tabs.jsx';
import VoiceInfoDialog, { saveVoice } from './library/VoiceInfoDialog.jsx';

const QUALITY = { x_low: tx('VERY_LOW'), low: tx('LOW'), medium: tx('MEDIUM_2'), high: tx('HIGH') };
const voiceUrl = name => '/api/library/installed/' + encodeURIComponent(name);

export default function LibraryPage({ active }) {
  const { voices, refreshVoices } = useApp();
  const { items: catalog, error, reload } = useAsyncList('/api/library/catalog', { active }); // null = not loaded yet
  const [filter, setFilter] = useState({ lang: 'vi', quality: '', q: '' });
  const [busy, setBusy] = useState({}); // key -> "Downloading 40%"
  const [playing, setPlaying] = useState({ key: '', label: '' });
  const [dialog, setDialog] = useState(null); // {voice, isNew}
  const audio = useRef(null), asked = useRef(new Set());
  const [adding, setAdding] = useState(false);
  const [tab, setTab] = useState('installed');
  const alive = useRef(true);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);

  // files copied in by hand show up on their own: re-scan while the tab is open and when the window regains focus
  useEffect(() => {
    if (!active) return;
    refreshVoices();
    const timer = setInterval(() => { if (!document.hidden) refreshVoices(); }, 5000);
    window.addEventListener('focus', refreshVoices);
    return () => { clearInterval(timer); window.removeEventListener('focus', refreshVoices); };
  }, [active, refreshVoices]);
  useEffect(() => {
    if (!active || dialog) return;
    const fresh = voices.piper.find(x => x.needsInfo && !x.busy && !asked.current.has(x.name));
    if (fresh) { asked.current.add(fresh.name); setDialog({ voice: fresh, isNew: true }); }
  }, [active, voices.piper, dialog]);

  const play = key => {
    audio.current?.pause();
    const a = audio.current = new Audio('/api/library/sample/' + encodeURIComponent(key));
    const label = text => { if (audio.current === a) setPlaying({ key, label: text }); };
    const done = () => { if (audio.current === a) setPlaying({ key: '', label: '' }); };
    label(tx('LOADING'));
    a.onplaying = () => label(tx('PLAYING'));
    a.onended = a.onpause = done;
    a.onerror = () => { label(tx('NO_PREVIEW')); setTimeout(done, 2500); };
    a.play().catch(() => {});
  };
  const fetchVoice = async key => {
    const url = '/api/library/download/' + encodeURIComponent(key);
    const show = text => setBusy(b => ({ ...b, [key]: text }));
    show(tx('DOWNLOADING_0'));
    try {
      let d = await api(url, { method: 'POST' });
      for (let failed = 0; d.status === 'running';) {
        show(tx('DOWNLOADING_2', d.pct)); await sleep(1000);
        if (!alive.current) return;
        // the server goes on downloading while a status request fails: give up after 20 in a row
        try { d = await api(url); failed = 0; } catch (e) { if (++failed >= 20) throw e; }
      }
      if (d.status === 'error') throw new Error(fromServer(d.errorCode, d.errorArgs, d.error));
      reload(); // the fresh catalog carries the installed flag
      refreshVoices();
    } catch (e) { alert((tx('DOWNLOAD_FAILED') + ' ') + e.message); }
    finally { show(''); }
  };
  const removeVoice = name => {
    if (confirm(tx('DELETE_VOICE_FROM_THIS_MACHINE', name))) api(voiceUrl(name), { method: 'DELETE' }).then(refreshVoices).catch(e => alert(e.message));
  };
  const add = async e => {
    e.preventDefault();
    const form = e.target;
    if (adding) return;
    setAdding(true);
    try { await api('/api/library/installed', { body: new FormData(form) }); form.reset(); refreshVoices(); } catch (er) { alert(er.message); }
    setAdding(false);
  };

  const langs = [...new Map((catalog || []).map(x => [x.lang, x.langName + ' · ' + x.langNative])).entries()].sort((a, b) => a[1].localeCompare(b[1]));
  const rows = (catalog || []).filter(x => (!filter.lang || x.lang === filter.lang) && (!filter.quality || x.quality === filter.quality) && x.key.toLowerCase().includes(filter.q.toLowerCase()));
  const set = k => value => setFilter(f => ({ ...f, [k]: value }));
  const listen = (key, short) => {
    const now = playing.key === key ? playing.label : '';
    return <Button size="sm" aria-label={named(now || tx('PREVIEW'), key)} onClick={() => play(key)}>
      {now || (short ? <Icon d={I.play} size={14} /> : tx('PREVIEW'))}
    </Button>;
  };

  const storeCols = [
    { key: 'voice', title: tx('VOICE') },
    { key: 'lang', title: tx('LANGUAGE') },
    { key: 'quality', title: tx('QUALITY') },
    { key: 'size', title: tx('SIZE'), align: 'right' },
    { key: 'act', title: '' },
  ];
  const installedCols = [
    { key: 'name', title: tx('NAME') },
    { key: 'label', title: tx('LABEL_NOTE') },
    { key: 'size', title: tx('SIZE'), align: 'right' },
    { key: 'act', title: '' },
  ];

  return <>
    <Tabs id="lib" label={tx('VOICE_LIB_TABS')} tabs={[['installed', tx('VOICE_LIB_TAB_INSTALLED')], ['store', tx('VOICE_LIB_TAB_STORE')]]} on={tab} setOn={setTab}>
    <div hidden={tab !== 'store'}>
    <Card title={tx('DOWNLOADABLE_VOICES')}>
      <div className="grid">
        <Field label={tx('LANGUAGE')}><Select value={filter.lang} onChange={set('lang')} options={[['', tx('ALL_LANGUAGES')], ...langs]} /></Field>
        <Field label={tx('QUALITY')}><Select value={filter.quality} onChange={set('quality')} options={[['', tx('ALL')], ['x_low', tx('VERY_LOW_2')], ['low', tx('LOW_2')], ['medium', tx('MEDIUM')], ['high', tx('HIGH_2')]]} /></Field>
        <Field label={tx('SEARCH')}><Text value={filter.q} onChange={set('q')} placeholder={tx('VOICE_NAME_2')} /></Field>
      </div>
      <div style={{ marginTop: 12 }}>
        <ErrorBanner error={error} onRetry={reload} retryLabel={tx('RETRY')} />
        {!error && (!catalog ? <p className="hint" role="status">{tx('GETTING_LIST')}</p>
          : <DataTable className="tbl lt" label={tx('DOWNLOADABLE_VOICES')} columns={storeCols} rows={rows} empty={<Empty>{tx('NO_MATCHING_VOICE')}</Empty>}
            renderRow={x => <tr key={x.key}>
              <td><b>{x.name}</b>{x.speakers > 1 && <span className="hint">{' '}{tx('SPEAKERS', x.speakers)}</span>}</td>
              <td>{x.langName} ({x.region})</td><td>{QUALITY[x.quality] || x.quality}</td><td style={{ textAlign: 'right' }}>{x.sizeMb} MB</td>
              <td className="act">{listen(x.key)} {x.installed ? <StatusBadge tone="ok">{tx('DOWNLOADED')}</StatusBadge>
                : <Button size="sm" disabled={!!busy[x.key]} aria-label={named(busy[x.key] || tx('DOWNLOAD_2'), x.key)} onClick={() => fetchVoice(x.key)}>{busy[x.key] || tx('DOWNLOAD_2')}</Button>}</td>
            </tr>} />)}
      </div>
      <p className="hint">{tx('SOURCE_PUBLIC_PIPER_VOICE_SET_HUGGING', <code>rhasspy/piper-voices</code>)}</p>
    </Card>
    </div>
    <div hidden={tab !== 'installed'}>
    <Card title={tx('DOWNLOADED_TO_THIS_MACHINE')}>
      <DataTable className="tbl lt" label={tx('DOWNLOADED_TO_THIS_MACHINE')} columns={installedCols} rows={voices.piper}
        empty={<Empty>{tx('NO_VOICES_YET_DOWNLOAD_FROM_LIST', <code>models/voices</code>)}</Empty>}
        renderRow={x => <tr key={x.name}>
          <td style={{ overflowWrap: 'anywhere' }}><code>{x.name}</code>{!x.hasConfig && <>{' '}<StatusBadge tone="warn">{tx('MISSING_ONNX_JSON')}</StatusBadge></>}</td>
          <td translate="no" style={{ overflowWrap: 'anywhere' }}>{x.label}{(x.note || x.noteCode) && <div className="hint" translate="no">{x.noteCode ? fromServer(x.noteCode, null, x.note) : x.note}</div>}{x.needsInfo && <>{' '}<StatusBadge tone="warn">{tx('NO_INFORMATION')}</StatusBadge></>}</td>
          <td style={{ textAlign: 'right' }}>{x.sizeMb} MB</td>
          <td className="act">{listen(x.name, true)} <Button size="sm" aria-label={named(tx('EDIT'), x.name)} onClick={() => setDialog({ voice: x, isNew: false })}>{tx('EDIT')}</Button> <Button size="sm" variant="danger" aria-label={named(tx('DELETE'), x.name)} onClick={() => removeVoice(x.name)}>{tx('DELETE')}</Button></td>
        </tr>} />
      <p className="hint">{tx('CAN_ALSO_COPY_FILES_INTO_FOLDER', <code>.onnx</code>, <code>.onnx.json</code>, <code>models/voices</code>, <b>{tx('VIDEO_DUBBING_PIPER')}</b>)}</p>
      <form onSubmit={add} style={{ marginTop: 12 }}><div className="grid">
        <Field label={tx('MODEL_ONNX')}><input type="file" name="model" accept=".onnx" required /></Field>
        <Field label={tx('CONFIG_ONNX_JSON')}><input type="file" name="config" accept=".json" required /></Field>
        <Field label={tx('LABEL_OPTIONAL')}><input type="text" name="label" /></Field></div>
        <Button type="submit" variant="primary" style={{ marginTop: 12 }} busy={adding}>{tx('ADD_VOICE')}</Button></form>
    </Card>
    </div>
    </Tabs>
    {dialog && <VoiceInfoDialog key={dialog.voice.name} {...dialog}
      onSave={async body => { await saveVoice(dialog.voice.name, body); setDialog(null); refreshVoices(); }}
      onClose={async () => { setDialog(null); if (dialog.isNew) await saveVoice(dialog.voice.name, {}).catch(() => {}); refreshVoices(); }} />}
  </>;
}

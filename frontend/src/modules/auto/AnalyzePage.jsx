/* 2.1 F4 "analyze": pick a video, ffmpeg detects its scenes on this machine, the page lists one row per shot with
   its frame, timing and (with AI on) a classification + remake plan. Data comes from AnalyzeController.cs. */
import { tx } from '../../i18n/core.js';
import { useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { responseError } from '../../lib/api.js';
import { Card, Msg, Empty, PathInput, Wide } from '../../components/ui.jsx';
import Mascot from '../../components/Mascot.jsx';

const fmt = s => (s == null || !Number.isFinite(+s) ? '0' : (+s).toFixed(1));

export default function AnalyzePage({ active }) { // eslint-disable-line no-unused-vars
  const { setup } = useApp();
  const [file, setFile] = useState('');
  const [useAi, setUseAi] = useState(false);
  const [scenes, setScenes] = useState([]);
  const [running, setRunning] = useState(false);
  const [msg, setMsg] = useState(null);
  const [failed, setFailed] = useState(new Set()); // frame indexes whose image would not load
  const abort = useRef(null);

  const doBreakdown = async () => {
    if (!file || running) return;
    setRunning(true); setMsg(null); setScenes([]); setFailed(new Set());
    const ac = new AbortController(); abort.current = ac;
    try {
      const r = await fetch('/api/analyze/breakdown', { method: 'POST', headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ file, useAi }), signal: ac.signal });
      if (!r.ok) throw responseError(r, await r.text());
      const d = await r.json();
      setScenes(d.scenes || []);
      setMsg({ ok: true, text: tx('ANALYZE_DONE', (d.scenes || []).length) });
    } catch (e) { setMsg(e.name === 'AbortError' ? { ok: true, text: tx('ANALYZE_BREAKDOWN_CANCELLED') } : { text: e.message }); }
    finally { setRunning(false); if (abort.current === ac) abort.current = null; }
  };

  return <div>
    <Card title={tx('ANALYZE')}>
      <label className="f" htmlFor="an-file">{tx('ANALYZE_FILE_LABEL')}</label>
      <PathInput id="an-file" value={file} onChange={setFile} placeholder={tx('ANALYZE_FILE_PH')} />
      <label className="f" htmlFor="an-ai" style={{ marginTop: 12, display: 'flex', alignItems: 'center', gap: 8 }}>
        <input type="checkbox" id="an-ai" checked={useAi} onChange={e => setUseAi(e.target.checked)} />
        {tx('ANALYZE_USE_AI')}
      </label>
      <p className="hint">{tx('ANALYZE_USE_AI_HINT')}</p>
      <div style={{ marginTop: 12 }}>
        <button type="button" className="go" id="an-breakdown" disabled={!setup.ready || !file || running} onClick={doBreakdown}>
          {running ? tx('ANALYZE_BREAKDOWNING') : tx('ANALYZE_BREAKDOWN_BTN')}</button>{' '}
        {running && <button type="button" className="pick" id="an-cancel" onClick={() => abort.current?.abort()}>{tx('CANCEL')}</button>}
      </div>
      {!setup.ready && <p className="hint">{tx('ANALYZE_SETUP_WAIT')}</p>}
      <Msg msg={msg} />
    </Card>

    <Card title={tx('ANALYZE_RESULT_CARD')}>
      {running && <div className="res job-run" role="status"><Mascot motion="working" size={44} />
        <p style={{ margin: 0 }}>{tx('ANALYZE_BREAKDOWNING')}</p><div className="bar"><i /></div></div>}
      {!running && !scenes.length && <Empty>{tx('ANALYZE_EMPTY')}</Empty>}
      {!!scenes.length && <>
        <p className="hint">{tx('ANALYZE_SCENE_COUNT', scenes.length)}</p>
        <Wide label={tx('ANALYZE_RESULT_CARD')}><table className="lt" id="an-scenes"><tbody>
          <tr><th aria-label={tx('ANALYZE_COL_FRAME')} /><th>{tx('ANALYZE_COL_SCENE')}</th><th>{tx('ANALYZE_TIME')}</th><th>{tx('ANALYZE_COL_TYPE')}</th><th>{tx('ANALYZE_COL_DESCRIPTION')}</th><th>{tx('ANALYZE_COL_PLAN')}</th></tr>
          {scenes.map((s, i) => <tr key={i}>
            <td style={{ width: 120 }}>{!failed.has(i) && s.framePng
              ? <img src={`/api/analyze/frame/${i}`} alt={tx('ANALYZE_COL_SCENE') + ' ' + (i + 1)} loading="lazy" style={{ width: '100%', borderRadius: 6, display: 'block' }}
                onError={() => setFailed(old => new Set([...old, i]))} />
              : <span className="hint">—</span>}</td>
            <td>#{s.index + 1}</td>
            <td>{fmt(s.startSec)}–{fmt(s.endSec)} s</td>
            <td>{s.type || '—'}</td>
            <td translate="no">{s.description || '—'}</td>
            <td translate="no">{s.remakePlan || '—'}</td>
          </tr>)}
        </tbody></table></Wide>
        <p className="hint">{tx('ANALYZE_FILES_FOLDER_HINT')}</p>
      </>}
    </Card>
  </div>;
}

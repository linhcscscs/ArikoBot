/* Compose render output card and session history list. */
import { tx, fromServer, named } from '../../../i18n/core.js';
import { sizeLabel, formatBytes } from '../../../lib/compose.js';
import { Button, Card, Empty, ErrorBanner, Msg, StatusBadge, Wide } from '../../../components/ui.jsx';
import { I } from '../../../shell/Icon.jsx';
import Mascot from '../../../components/Mascot.jsx';

const vidUrl = name => '/api/compose/video/' + encodeURIComponent(name);
const dirOf = p => p.slice(0, Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\')));

export default function ComposeResultCard({
  setupReady, canSend, rendering, size, fps, dur, elapsed,
  renderMsg, copyMsg, activeVideo, history,
  onRender, onCancel, onCopyPath, onPlay, onVideoError,
}) {
  return <>
    <Card title={tx('COMPOSE_RENDER_CARD')}>
      <div className="pathrow" style={{ alignItems: 'center' }}>
        <Button variant="primary" id="cp-render" icon={I.play} disabled={!canSend} busy={rendering} onClick={onRender}>{tx('COMPOSE_RENDER_BTN')}</Button>
        {rendering && <StatusBadge tone="run">{elapsed}s</StatusBadge>}
      </div>
      {!setupReady && <p className="hint">{tx('COMPOSE_SETUP_WAIT')}</p>}
      <p className="hint">{tx('COMPOSE_RENDER_HINT')}</p>
      {rendering && <div className="res job-run" role="status"><Mascot motion="working" size={44} />
        <div><p style={{ margin: 0 }}>{tx('COMPOSE_RENDERING', sizeLabel(size), fps, dur, elapsed)}</p><div className="bar"><i /></div></div>
        <Button variant="danger" size="sm" id="cp-cancel" icon={I.stop} onClick={onCancel}>{tx('CANCEL')}</Button></div>}
      {renderMsg && !renderMsg.ok ? <ErrorBanner error={renderMsg.text} /> : <Msg msg={renderMsg} />}
      {activeVideo && <div className="res ok" id="cp-result"><Mascot className="aside" motion="success" size={40} />
        <b>{tx('COMPOSE_DONE_META', activeVideo.name, formatBytes(activeVideo.bytes), (activeVideo.ms / 1000).toFixed(1))}</b>
        <video id="cp-video" controls preload="metadata" key={activeVideo.name} style={{ display: 'block', width: '100%', maxHeight: 360, marginTop: 10, borderRadius: 8 }}
          src={vidUrl(activeVideo.name)} onError={() => onVideoError(fromServer('NO_VIDEO_FILE_OR_LINK', activeVideo.name))} />
        <div className="files">
          <a id="cp-download" href={vidUrl(activeVideo.name)} download={activeVideo.name}>{tx('COMPOSE_DOWNLOAD_MP4')}</a>
          <Button size="sm" id="cp-copy-path" icon={I.copy} onClick={() => onCopyPath(activeVideo)}>{tx('COMPOSE_COPY_PATH')}</Button>
        </div>
        <Msg msg={copyMsg} />
        <p className="hint" translate="no"><code>{activeVideo.video}</code></p>
      </div>}
    </Card>

    <Card title={tx('COMPOSE_FILES_CARD')}>
      {!history.length ? <Empty>{tx('COMPOSE_FILES_EMPTY')}</Empty> :
        <Wide label={tx('COMPOSE_FILES_CARD')}><table className="lt" id="cp-files"><tbody>
          <tr><th>{tx('COMPOSE_COL_FILE')}</th><th>{tx('COMPOSE_PARAMS')}</th><th>{tx('COMPOSE_SIZE_TIME')}</th><th aria-label={tx('ACTIONS')} /></tr>
          {history.map(v => <tr key={v.name} className={activeVideo?.name === v.name ? 'cp-row-on' : undefined}>
            <td translate="no">{v.name}</td>
            <td>{sizeLabel(v.resolution)} · {v.fps} fps · {v.seconds} s</td>
            <td>{formatBytes(v.bytes)} · {(v.ms / 1000).toFixed(1)} s</td>
            <td className="act">
              <button type="button" className="pick" aria-label={named(tx('COMPOSE_PLAY'), v.name)} onClick={() => onPlay(v)}>{tx('COMPOSE_PLAY')}</button>{' '}
              <a className="pick" href={vidUrl(v.name)} download={v.name}>{tx('DOWNLOAD')}</a>{' '}
              <button type="button" className="pick" aria-label={named(tx('COMPOSE_COPY_PATH'), v.name)} onClick={() => onCopyPath(v)}>{tx('COMPOSE_COPY_PATH')}</button>
            </td></tr>)}
        </tbody></table></Wide>}
      <p className="hint">{tx('COMPOSE_FILES_FOLDER_HINT', activeVideo ? ' (' + dirOf(activeVideo.video) + ')' : '')}</p>
    </Card>
  </>;
}

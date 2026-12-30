/* Screenshot & Screen/Window Recorder controls + Ariko Bot ecosystem handoff. */
import { tx } from '../../../i18n/core.js';
import { Button, Card, Check, Field, Select, StatusBadge, Text } from '../../../components/ui.jsx';
import { I } from '../../../shell/Icon.jsx';
import { formatBytes, formatClock } from './captureUtils.js';

const FORMATS = [['png', 'PNG'], ['webp', 'WebP'], ['jpg', 'JPG']];
const FPS_LIST = [['30', '30 FPS'], ['60', '60 FPS']];

export default function RecorderControls({
  selected,
  selectedItem,
  mics,
  opts,
  status,
  busy,
  lastShot,
  lastVideo,
  copied,
  onOptsChange,
  onScreenshot,
  onStart,
  onPause,
  onResume,
  onStop,
  onCopy,
  onSendVideo,
  onSendShorts,
  onSendAnalyze,
  onSendPost,
  onSendComic,
  onSendThumb,
}) {
  const recState = status?.state || 'idle';
  const recording = recState === 'recording';
  const paused = recState === 'paused';
  const active = recording || paused;
  const isWindow = selected?.kind === 'window' && selectedItem?.pid > 0;

  const micOptions = [['', tx('CAP_AUDIO_MIC_NONE')], ...(mics || []).map(m => [m, m])];
  const badgeTone = recording ? 'run' : paused ? 'warn' : 'neutral';
  const badgeText = recording ? tx('CAP_STATE_RECORDING') : paused ? tx('CAP_STATE_PAUSED') : tx('READY');

  return (
    <>
      <Card title={tx('CAP_SHOT_TITLE')} id="cap-shot-card">
        <div className="grid">
          <Field label={tx('CAP_SHOT_FORMAT')}>
            <Select id="cap-shot-format" value={opts.format} onChange={v => onOptsChange({ format: v })} options={FORMATS} />
          </Field>
          <Field label={tx('CAP_CUSTOM_NAME')}>
            <Text id="cap-name" value={opts.name} placeholder={tx('CAP_NAME_PLACEHOLDER')} onChange={v => onOptsChange({ name: v })} />
          </Field>
        </div>
        <div className="cap-controls">
          <Button
            variant="accent"
            id="cap-shot-btn"
            icon={I.camera}
            busy={busy === 'shot'}
            disabled={!selected || !!busy}
            onClick={onScreenshot}
          >
            {tx('CAP_TAKE_SHOT')}
          </Button>
        </div>
        {lastShot?.out && (
          <div className="cap-output" role="status" id="cap-shot-result">
            <div><strong>{tx('CAP_SHOT_SAVED')}</strong> ({lastShot.width}×{lastShot.height})</div>
            <div className="cap-output-path" translate="no">{lastShot.out}</div>
            <div className="cap-handoff">
              <Button size="sm" icon={I.copy} onClick={() => onCopy(lastShot.out)}>
                {copied === lastShot.out ? tx('CAP_COPIED') : tx('CAP_COPY_PATH')}
              </Button>
              <Button size="sm" icon={I.image} onClick={() => onSendComic(lastShot.out)}>
                {tx('CAP_SEND_COMIC')}
              </Button>
              <Button size="sm" icon={I.film} onClick={() => onSendThumb(lastShot.out)}>
                {tx('CAP_SEND_THUMB')}
              </Button>
            </div>
          </div>
        )}
      </Card>

      <Card title={tx('CAP_REC_TITLE')} id="cap-rec-card">
        <div className="grid">
          <Field label={tx('CAP_FPS')}>
            <Select id="cap-fps" value={String(opts.fps)} disabled={active} onChange={v => onOptsChange({ fps: Number(v) })} options={FPS_LIST} />
          </Field>
          <Field label={tx('CAP_AUDIO_MIC')}>
            <Select id="cap-mic" value={opts.mic} disabled={active} onChange={v => onOptsChange({ mic: v })} options={micOptions} />
          </Field>
        </div>

        <div className="checks" style={{ marginTop: 12 }}>
          <Check
            id="cap-audio-sys"
            checked={opts.audioSystem}
            disabled={active || opts.audioApp}
            onChange={v => onOptsChange({ audioSystem: v })}
          >
            {tx('CAP_AUDIO_SYSTEM')}
          </Check>
          <Check
            id="cap-audio-app"
            checked={opts.audioApp && isWindow}
            disabled={active || !isWindow}
            onChange={v => onOptsChange({ audioApp: v, ...(v ? { audioSystem: false } : {}) })}
          >
            {tx('CAP_AUDIO_APP')}
          </Check>
        </div>
        <p className="hint">{tx('CAP_AUDIO_HINT')}</p>

        <div className="cap-controls">
          {!active ? (
            <Button
              variant="primary"
              id="cap-start"
              icon={I.record}
              busy={busy === 'start'}
              disabled={!selected || !!busy}
              onClick={onStart}
            >
              {tx('CAP_START_REC')}
            </Button>
          ) : (
            <>
              {recording ? (
                <Button id="cap-pause" icon={I.pause} busy={busy === 'pause'} disabled={!!busy} onClick={onPause}>
                  {tx('CAP_PAUSE')}
                </Button>
              ) : (
                <Button variant="accent" id="cap-resume" icon={I.play} busy={busy === 'resume'} disabled={!!busy} onClick={onResume}>
                  {tx('CAP_RESUME')}
                </Button>
              )}
              <Button variant="danger" id="cap-stop" icon={I.stop} busy={busy === 'stop'} disabled={!!busy} onClick={onStop}>
                {tx('CAP_STOP_REC')}
              </Button>
            </>
          )}
          <StatusBadge tone={badgeTone} id="cap-state-badge">
            {recording && <span className="cap-rec-dot" aria-hidden="true" />}
            {badgeText}
          </StatusBadge>
        </div>

        {(active || (status?.frames > 0)) && (
          <div className="cap-stats" role="status" aria-live="polite" id="cap-stats">
            <div className="cap-stat">
              <span className="cap-stat-label">{tx('CAP_STAT_TIME')}</span>
              <span className="cap-stat-val">{formatClock(status?.elapsedMs)}</span>
            </div>
            <div className="cap-stat">
              <span className="cap-stat-label">{tx('CAP_STAT_SIZE')}</span>
              <span className="cap-stat-val">{formatBytes(status?.bytes)}</span>
            </div>
            <div className="cap-stat">
              <span className="cap-stat-label">{tx('CAP_STAT_FRAMES')}</span>
              <span className="cap-stat-val">{status?.frames ?? 0}</span>
            </div>
            {status?.encoder && (
              <div className="cap-stat">
                <span className="cap-stat-label">{tx('CAP_STAT_ENCODER')}</span>
                <span className="cap-stat-val" translate="no">{status.encoder}</span>
              </div>
            )}
          </div>
        )}

        {(status?.diskLow || status?.warning) && (
          <div className="banner" role="alert" id="cap-disk-warn">
            {status.warning || tx('CAP_DISK_LOW')}
          </div>
        )}

        {lastVideo?.out && !active && (
          <div className="cap-output" role="status" id="cap-rec-result">
            <div><strong>{tx('CAP_REC_SAVED')}</strong></div>
            <div className="cap-output-path" translate="no">{lastVideo.out}</div>
            {lastVideo.cursorLog && (
              <div className="hint" translate="no">{tx('CAP_CURSOR_LOG_SAVED', lastVideo.cursorLog)}</div>
            )}
            <div className="cap-handoff">
              <Button size="sm" variant="accent" icon={I.play} onClick={() => onSendVideo(lastVideo.out)} id="cap-to-video">
                {tx('CAP_SEND_VIDEO')}
              </Button>
              <Button size="sm" icon={I.film} onClick={() => onSendShorts(lastVideo.out)} id="cap-to-shorts">
                {tx('CAP_SEND_SHORTS')}
              </Button>
              <Button size="sm" icon={I.search} onClick={() => onSendAnalyze(lastVideo.out)} id="cap-to-analyze">
                {tx('CAP_SEND_ANALYZE')}
              </Button>
              <Button size="sm" icon={I.upload} onClick={() => onSendPost(lastVideo.out)} id="cap-to-post">
                {tx('CAP_SEND_POST')}
              </Button>
              <Button size="sm" icon={I.copy} onClick={() => onCopy(lastVideo.out)}>
                {copied === lastShot?.out ? tx('CAP_COPY_PATH') : copied === lastVideo.out ? tx('CAP_COPIED') : tx('CAP_COPY_PATH')}
              </Button>
            </div>
          </div>
        )}
      </Card>
    </>
  );
}

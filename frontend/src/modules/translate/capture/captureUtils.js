/* Pure helpers for the Capture & Screen Recorder page (docs/specs/capture-plan.md §1). */

export function formatClock(ms) {
  const total = Math.max(0, Math.floor((Number(ms) || 0) / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = n => String(n).padStart(2, '0');
  return h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

export function formatBytes(bytes) {
  const n = Math.max(0, Number(bytes) || 0);
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
  return `${(n / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function targetOf(kind, item) {
  if (!item) return null;
  return kind === 'window'
    ? { kind: 'window', hwnd: item.hwnd }
    : { kind: 'monitor', index: item.index };
}

export function targetKey(target) {
  if (!target) return '';
  return target.kind === 'window' ? `window:${target.hwnd}` : `monitor:${target.index}`;
}

export function thumbnailUrl(target, maxWidth = 360, rev = 0) {
  if (!target) return '';
  const id = target.kind === 'window' ? target.hwnd : target.index;
  return `/api/capture/thumbnail/${encodeURIComponent(target.kind)}/${encodeURIComponent(String(id))}?maxWidth=${maxWidth}&t=${rev}`;
}

/* Convert a normalized [0..1] crop region into physical HiDPI pixels for capture.exe. */
export function regionToPixels(norm, source) {
  if (!norm || !source || !(source.width > 0) || !(source.height > 0)) return null;
  const x = Math.max(0, Math.min(source.width - 1, Math.round(norm.x * source.width)));
  const y = Math.max(0, Math.min(source.height - 1, Math.round(norm.y * source.height)));
  const width = Math.max(2, Math.min(source.width - x, Math.round(norm.w * source.width)));
  const height = Math.max(2, Math.min(source.height - y, Math.round(norm.h * source.height)));
  return { x, y, width, height };
}

export function buildScreenshotRequest({ target, region, cursor, border, format, name, exportDir }) {
  const body = {
    target: target || { kind: 'monitor', index: 0 },
    cursor: !!cursor,
    border: !!border,
    format: format || 'png',
  };
  if (region) body.region = region;
  if (name && name.trim()) body.name = name.trim();
  if (exportDir && exportDir.trim()) body.exportDir = exportDir.trim();
  return body;
}

export function buildStartRequest({ target, region, fps, audio, cursor, border, recordCursorLog, name, exportDir }) {
  const body = {
    target: target || { kind: 'monitor', index: 0 },
    fps: Number(fps) || 30,
    audio: {
      system: !!audio?.system,
      ...(audio?.appPid ? { appPid: Number(audio.appPid) } : {}),
      ...(audio?.mic ? { mic: audio.mic } : {}),
    },
    cursor: !!cursor,
    border: !!border,
    recordCursorLog: !!recordCursorLog,
  };
  if (region) body.region = region;
  if (name && name.trim()) body.name = name.trim();
  if (exportDir && exportDir.trim()) body.exportDir = exportDir.trim();
  return body;
}

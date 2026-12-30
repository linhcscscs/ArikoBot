/* Pure helpers for ScreenPage: region defaults, frame diff fingerprint, and crop snapshot. */

export const area = (over = {}) => ({ id: Math.random().toString(36).slice(2, 8), on: true, x: 0, y: 0, w: 1, h: 1, src: 'en', tgt: 'vi', delay: '1000', ...over });
export const whole = r => r.x === 0 && r.y === 0 && r.w === 1 && r.h === 1;

export const defaultScreenPrefs = () => ({ ai: false, overlay: true, size: '0', opacity: '0.8', regions: [area()] });
export const parseScreenPrefs = raw => {
  const kept = JSON.parse(raw) || {};
  return { ai: false, overlay: true, size: '0', opacity: '0.8', ...kept, regions: kept.regions?.length ? kept.regions : [area()] };
};

/* a tiny grey copy of the area: enough to notice that it changed */
export function fingerprint(canvas) {
  const small = document.createElement('canvas');
  small.width = 48; small.height = 27;
  const g = small.getContext('2d');
  g.drawImage(canvas, 0, 0, 48, 27);
  const d = g.getImageData(0, 0, 48, 27).data;
  return Array.from({ length: 48 * 27 }, (_, i) => d[i * 4] + d[i * 4 + 1] + d[i * 4 + 2]);
}

export const changed = (a, b) => !a || a.filter((v, i) => Math.abs(v - b[i]) > 45).length > 3;

export function snap(video, r) {
  const canvas = document.createElement('canvas');
  const w = r.w * video.videoWidth, h = r.h * video.videoHeight, scale = Math.min(1, 1600 / w);
  canvas.width = Math.max(1, w * scale); canvas.height = Math.max(1, h * scale);
  canvas.getContext('2d').drawImage(video, r.x * video.videoWidth, r.y * video.videoHeight, w, h, 0, 0, canvas.width, canvas.height);
  return canvas;
}

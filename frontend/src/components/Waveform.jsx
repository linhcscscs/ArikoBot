/* 20 s of the audio around the playhead with the subtitle lines on it; click to move there. */
import { tx } from '../i18n/core.js';
import { useEffect, useRef } from 'react';

const SPAN = 20, RATE = 20; // seconds shown; peaks per second (as written by the pipeline)

export default function Waveform({ peaks, rows, now, onSeek }) {
  const canvas = useRef(null);
  const from = Math.max(0, now - SPAN / 2);
  useEffect(() => {
    const c = canvas.current, g = c.getContext('2d'), x = t => (t - from) / SPAN * c.width;
    g.clearRect(0, 0, c.width, c.height);
    rows.forEach((r, i) => {
      g.fillStyle = i % 2 ? '#4f8cff33' : '#3ecf8e33';
      g.fillRect(x(parseFloat(r.start)), 0, x(parseFloat(r.end)) - x(parseFloat(r.start)), c.height);
    });
    g.fillStyle = '#8b93a7';
    for (let i = Math.floor(from * RATE); i < Math.min(peaks.length, (from + SPAN) * RATE); i++) {
      const h = Math.max(1, peaks[i] * c.height);
      g.fillRect(x(i / RATE), (c.height - h) / 2, c.width / SPAN / RATE - 0.5, h);
    }
    g.fillStyle = '#ff6b6b';
    g.fillRect(x(Math.max(0, now)), 0, 2, c.height);
  }, [peaks, rows, now, from]);
  return <canvas ref={canvas} id="wave" width="880" height="70" role="img" aria-label={tx('WAVEFORM_AROUND_CURRENT_PLAYBACK_POSITION')}
    style={{ width: '100%', cursor: 'pointer', marginTop: 8, background: 'var(--bg)', borderRadius: 8 }}
    onClick={e => { const b = e.currentTarget.getBoundingClientRect(); onSeek(from + (e.clientX - b.left) / b.width * SPAN); }} />;
}

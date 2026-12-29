/* The mascot, drawn inline so its layers can move: <Mascot motion="idle" size={48} />. The motions are plain CSS (mascot.css). */
import { useEffect, useState } from 'react';
import art from '../../../assets/icon.svg?raw';
import './mascot.css';

// one-shots, in ms (MOTIONS.md): they end in the normal pose and hand over to idle
const ONCE = { intro: 1900, success: 1400, wake: 1300, wave: 1600, wink: 900, surprised: 1100, outro: 1100 };
const INNER = art.replace(/^[\s\S]*?<svg[^>]*>/, '').replace(/<\/svg>\s*$/, '').replace(/<style[\s\S]*?<\/style>/g, '');
let count = 0;

/* hover: a one-shot played when the pointer comes over it */
export default function Mascot({ motion = 'idle', size = 48, hover, className = '' }) {
  // gradients and the clip are found by id: each copy gets its own, so a hidden copy never leaves the others unpainted
  const [html] = useState(() => { const p = 'mk' + ++count + '-'; return INNER.replace(/\b(id="|url\(#|href="#)/g, '$1' + p); });
  const [now, setNow] = useState(motion);
  useEffect(() => setNow(motion), [motion]);
  useEffect(() => {
    if (!ONCE[now]) return;
    const t = setTimeout(() => setNow(ONCE[motion] ? 'idle' : motion), ONCE[now] + 300);
    return () => clearTimeout(t);
  }, [now, motion]);
  return <svg className={`mascot m-${now} ${className}`} viewBox="0 0 256 256" width={size} height={size} aria-hidden="true"
    onMouseEnter={hover ? () => setNow(hover) : undefined} dangerouslySetInnerHTML={{ __html: html }} />;
}

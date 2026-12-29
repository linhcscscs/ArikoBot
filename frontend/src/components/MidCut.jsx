/* Middle cut (docs/research/agy-notif-overflow.md, pattern K1): a long file name keeps both ends readable — the head
   shrinks with an ellipsis while the tail (".mp4", "→ vi") never goes. The browser measures the real pixel room, so
   it stays right at any width and any script; Array.from never splits a surrogate pair. */
export function splitMiddle(text, keepTail = 10) {
  const s = String(text || '');
  const chars = Array.from(s);
  if (chars.length <= keepTail + 6) return [s, ''];
  const dot = s.lastIndexOf('.');
  const extLen = dot > 0 && s.length - dot <= 8 ? Array.from(s.slice(dot)).length : 0;
  const tailLen = Math.min(Math.max(keepTail, extLen + 4), Math.floor(chars.length / 2));
  return [chars.slice(0, -tailLen).join(''), chars.slice(-tailLen).join('')];
}

export default function MidCut({ text, tail = 10, ...rest }) {
  const [head, end] = splitMiddle(text, tail);
  if (!end) return <span className="cut" translate="no" dir="auto" title={String(text || '')} {...rest}>{text}</span>;
  return <span className="mid-cut" translate="no" dir="auto" title={String(text || '')} {...rest}>
    <span className="mid-cut-head">{head}</span><span className="mid-cut-tail">{end}</span>
  </span>;
}

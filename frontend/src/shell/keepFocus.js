/* A control that takes itself away or is switched off by what it does (Delete on a row, Off, Cancel) would drop the focus to the body:
   the keyboard would start again at the top of the app. The focus goes instead to the nearest control left: after where it was in the
   same row or list, else before it, else further out. One switched off only while it works gets the focus back when it is on again,
   if no key was pressed and nothing clicked in between. Returns the function that stops it. */
const CTRL = 'a[href],button,input,select,textarea,summary,[tabindex]';
const usable = e => e.isConnected && e.matches(CTRL) && !e.disabled && e.tabIndex >= 0 && !e.closest('[inert]') && e.getClientRects().length > 0;
const inside = (e, back) => {
  if (!e?.isConnected) return null;
  if (usable(e)) return e;
  const all = [...e.querySelectorAll(CTRL)].filter(usable);
  return (back ? all.at(-1) : all[0]) || null;
};

export function keepFocus() {
  let path = [], lent = null; // path: from the focused control out, [element, its next sibling, its previous sibling] when it got the focus
  const mark = e => { path = []; lent = null; for (let p = e; p && p !== document.body; p = p.parentElement) path.push([p, p.nextElementSibling, p.previousElementSibling]); };
  const take = e => { if (e.target instanceof Element && e.target !== lent?.to) mark(e.target); }; // the focus went somewhere else: it is not given back
  const near = () => {
    for (let i = 1; i < path.length; i++) {
      const [box] = path[i], [child, next, prev] = path[i - 1];
      if (!box.isConnected) continue;
      const here = child.isConnected && child.parentElement === box;
      for (let s = here ? child.nextElementSibling : next?.parentElement === box ? next : null; s; s = s.nextElementSibling) { const f = inside(s); if (f) return f; }
      for (let s = here ? child.previousElementSibling : prev?.parentElement === box ? prev : null; s; s = s.previousElementSibling) { const f = inside(s, true); if (f) return f; }
      const f = inside(box); if (f) return f;
    }
    return null;
  };
  const check = () => {
    if (lent && document.activeElement === lent.to && usable(lent.from)) { const { from } = lent; lent = null; from.focus(); return; }
    const was = path[0]?.[0], at = document.activeElement;
    /* the browser takes the focus off a control that was switched off or hidden only when it next draws the page, and says nothing then:
       until then the focus is still on it, and this is the one time to see it */
    if (at !== document.body && at !== was || !was || was.isConnected && !was.disabled && was.getClientRects().length) return; // still there: the focus was left on purpose
    const to = near();
    if (!to) return;
    lent = was.isConnected ? { from: was, to } : null;
    to.focus();
  };
  const moved = () => { if (lent) mark(document.activeElement); }; // a key or a click while the control is off: the user went on from where the focus is now
  document.addEventListener('focusin', take);
  document.addEventListener('keydown', moved, true);
  document.addEventListener('pointerdown', moved, true);
  const watch = new MutationObserver(check);
  watch.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['disabled', 'hidden', 'class', 'style'] });
  return () => { document.removeEventListener('focusin', take); document.removeEventListener('keydown', moved, true); document.removeEventListener('pointerdown', moved, true); watch.disconnect(); };
}

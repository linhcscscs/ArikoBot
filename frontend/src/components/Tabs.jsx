import './Tabs.css';
/* A real tablist: arrow keys, Home and End move between tabs (WAI-ARIA tabs pattern, activation follows focus). */
export default function Tabs({ id, label, tabs, on, setOn, children }) {
  const move = (e, i) => {
    const n = { ArrowRight: (i + 1) % tabs.length, ArrowLeft: (i - 1 + tabs.length) % tabs.length, Home: 0, End: tabs.length - 1 }[e.key];
    if (n === undefined) return;
    e.preventDefault();
    setOn(tabs[n][0]);
    document.getElementById(`${id}-tab-${tabs[n][0]}`)?.focus();
  };
  return <>
    <div role="tablist" aria-label={label} className="bot-tabs">{tabs.map(([k, text], i) =>
      <button type="button" role="tab" key={k} id={`${id}-tab-${k}`} aria-selected={k === on} aria-controls={`${id}-panel`} tabIndex={k === on ? 0 : -1}
        onClick={() => setOn(k)} onKeyDown={e => move(e, i)}>{text}</button>)}</div>
    <div role="tabpanel" id={`${id}-panel`} aria-labelledby={`${id}-tab-${on}`} tabIndex={0} className="bot-panel">{children}</div>
  </>;
}

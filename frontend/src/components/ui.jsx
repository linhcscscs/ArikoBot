/* Small building blocks shared by every tab. */
import { tx, named } from '../i18n/core.js';
import { Children, cloneElement, isValidElement, useEffect, useId, useRef, useState } from 'react';
import { useApp } from '../context.jsx';
import { api } from '../lib/api.js';
import { ROLES, allSkills } from '../lib/skills.js';
import { namePreview } from '../lib/names.js';
import Mascot from './Mascot.jsx';

export const Card = ({ title, children, ...rest }) => <div className="card" {...rest}>{title && <h3>{title}</h3>}{children}</div>;
/* the label belongs to the first control inside, so a screen reader names it and a click on the label reaches it */
export function Field({ label, children }) {
  const own = useId();
  const [first, ...rest] = Children.toArray(children);
  const id = label && isValidElement(first) ? first.props.id || own : undefined;
  return <div>{label && <label className="f" htmlFor={id}>{label}</label>}{id ? cloneElement(first, { id }) : first}{rest}</div>;
}
/* a table that may be wider than the screen (a phone): it scrolls in this box, which then takes the focus (the arrow keys scroll it) and is named for a screen reader;
   focused, a box higher than the window shows its top below the top bar (the browser would leave it under the bar) */
export function Wide({ label, className = '', children, ...rest }) {
  const box = useRef(null), [wide, setWide] = useState(false);
  useEffect(() => { const b = box.current, f = () => setWide(b.scrollWidth > b.clientWidth + 1), o = new ResizeObserver(f); o.observe(b); for (const k of b.children) o.observe(k); f(); return () => o.disconnect(); });
  return <div ref={box} className={('wide ' + className).trim()} {...(wide ? { tabIndex: 0, role: 'region', 'aria-label': label, onFocus: e => e.target === e.currentTarget && e.target.scrollIntoView({ block: e.target.offsetHeight > innerHeight / 2 ? 'start' : 'nearest' }) } : {})} {...rest}>{children}</div>;
}
export const Hint = ({ children }) => <p className="hint">{children}</p>;
/* nothing here yet: the mascot dozes beside the sentence */
export const Empty = ({ children }) => <div className="empty"><Mascot motion="sleep" size={56} /><p className="hint">{children}</p></div>;
/* a message after an action: an error is an alert (said as it comes); "saved" lands in a status box that is there before it, or a screen reader may not say it */
export const Msg = ({ msg }) => <>{msg?.text && !msg.ok && <div className="res err" role="alert">{msg.text}</div>}<div role="status">{msg?.text && msg.ok && <div className="res ok">{msg.text}</div>}</div></>;

export const Select = ({ value, onChange, options, ...rest }) =>
  <select value={value} onChange={e => onChange(e.target.value)} {...rest}>{options.map(([v, t]) => <option key={v} value={v}>{t}</option>)}</select>;

/* a saved choice that is no longer offered (a deleted voice) stays visible, or the box would show another one than is sent */
export const withCurrent = (options, value, label = value) => !value || options.some(o => o[0] === value) ? options : [...options, [value, label]];

export const Text = ({ value, onChange, type = 'text', ...rest }) => <input type={type} value={value} onChange={e => onChange(e.target.value)} {...rest} />;
export const Area = ({ value, onChange, ...rest }) => <textarea value={value} onChange={e => onChange(e.target.value)} {...rest} />;

export const Check = ({ checked, onChange, children, small, ...rest }) =>
  <label className={'chk' + (small ? ' sm' : '')}><input type="checkbox" checked={checked} onChange={e => onChange(e.target.checked)} {...rest} /> {children}</label>;

export const colorStyle = { width: '100%', height: 38, background: 'var(--bg)', border: '1px solid var(--line)', borderRadius: 8 };

/* text box for a path on this machine, with the native chooser(s); a chooser's name ends with the box's label, so two of them differ */
export function PathInput({ id, value, onChange, placeholder, pick = [['file', tx('CHOOSE')]], startFromSelf }) {
  const { s, config } = useApp();
  const [of, setOf] = useState('');
  useEffect(() => setOf(id && document.querySelector(`label[for="${CSS.escape(id)}"]`)?.textContent.trim() || ''));
  const choose = async (kind, button) => {
    button.disabled = true;
    try {
      const start = startFromSelf ? value : (config.importRoot || s.imp || value);
      const r = await api(`/api/pick?kind=${kind}&start=${encodeURIComponent(start)}`);
      if (r.path) onChange(r.path);
    } catch (e) { alert((tx('COULD_NOT_OPEN_THE_PICKER') + ' ') + e.message + ('\n' + tx('PLEASE_TYPE_THE_PATH_DIRECTLY'))); }
    finally { button.disabled = false; if (document.activeElement === document.body) button.focus(); } // a disabled button loses the focus
  };
  return <div className="pathrow"><input type="text" id={id} value={value} placeholder={placeholder} onChange={e => onChange(e.target.value)} />
    {pick.map(([kind, label]) => <button type="button" className="pick" key={kind} aria-label={of ? named(label, of) : undefined} onClick={e => choose(kind, e.currentTarget)}>{label}</button>)}</div>;
}

/* name of the result files, asked just before starting; empty = the pattern from the settings tab */
export function NameField({ id, value, onChange }) {
  const { s } = useApp();
  return <div style={{ margin: '0 0 14px' }}><label className="f" htmlFor={id}>{tx('OUTPUT_FILE_NAME')}</label>
    <input type="text" id={id} value={value} maxLength={150} placeholder={s.name || tx('FROM_THE_ORIGINAL_FILE_NAME')} onChange={e => onChange(e.target.value)} />
    <p className="hint">{tx('TYPE_PROPER_NAMES_E_G_USE', <code>{tx('EPISODE_01')}</code>, <code>{'{name} {lang} {date} {time}'}</code>, (value || s.name) && <>{' '}{tx('EXAMPLE', <b>{namePreview(value || s.name)}</b>)}</>)}</p></div>;
}

/* skill chooser for one place: its own packs first; "" means none */
export function SkillSelect({ role, value, onChange, ...rest }) {
  const { skills } = useApp();
  const current = value ?? skills.def[role] ?? '';
  return <select value={current} onChange={e => onChange(e.target.value)} {...rest}>
    <option value="">{tx('NO_SKILL')}</option>
    {[role, ...Object.keys(ROLES).filter(r => r !== role)].map(r =>
      <optgroup key={r} label={ROLES[r]}>{allSkills(skills).filter(x => x.role === r).map(x => <option key={x.id} value={x.id} translate={x.builtin ? undefined : 'no'}>{x.name}</option>)}</optgroup>)}
  </select>;
}

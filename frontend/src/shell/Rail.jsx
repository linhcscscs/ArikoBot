/* The rail: one button per parent (data-group), the system one at the foot; a dot where a running job can be followed. */
import { tx } from '../i18n/core.js';
import Mascot from '../components/Mascot.jsx';
import { Icon } from './Icon.jsx';

export default function Rail({ parents, current, go, busy }) {
  const button = m => <button type="button" key={m.id} className="rb" data-group={m.id} title={m.name} aria-current={m.id === current} onClick={() => go(m.first.id)}>
    <Icon d={m.icon} /><span>{m.short || m.name}</span>{m.id === busy && <i className="dot" title={tx('JOB_RUNNING_NOW')} />}</button>;
  return <nav className="rail" aria-label={tx('RAIL_SECTIONS')}>
    <button type="button" className="brand" title={tx('BRAND_HOME')} aria-label={tx('BRAND_HOME')} onClick={() => go(parents[0].first.id)}><Mascot className="keep still" size={42} /></button>
    {parents.filter(m => m.id !== 'system').map(button)}
    <div className="grow" />
    {parents.filter(m => m.id === 'system').map(button)}
  </nav>;
}

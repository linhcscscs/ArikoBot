/* Switch off what is not used: a whole parent, a group of it, or one feature. A parent shows 'mixed' when only some are on.
   Under each feature: the downloadable parts its `needs` name, their size on disk, Download / Remove. */
import { tx, named } from '../../../i18n/core.js';
import { useApp } from '../../../state/AppContext.jsx';
import { MODULES } from '../../meta.js';
import { available, isFixed, leaves, state, turnParent } from '../../../lib/features.js';
import { Card, Check } from '../../../components/ui.jsx';
import { needs } from '../../../lib/needs.js';
import { useParts, partName, PartsDone, Leftovers } from './ModulesCard.jsx';
import '../system.css';

/* the same tree without the features this browser cannot offer, so counts match what is listed */
const usable = n => ({ ...n, features: (n.features || []).filter(f => available(f.id)), children: (n.children || []).map(usable) });
const count = (n, hidden) => { const ids = leaves(n).filter(f => !isFixed(f)); return [ids.filter(f => !hidden.includes(f.id)).length, ids.length]; };

export default function FeaturesCard({ active }) {
  const { hidden, setHidden, go } = useApp();
  const parts = useParts(active);
  // Download goes through the need dialog (licence, progress); its end says vt-modules and the list reloads
  // the row's feature ends the names: a part needed by several features has a button in each row
  const need = (n, f) => { const m = parts.list?.find(p => p.id === n.replace(/\?$/, '')); if (!m) return null;
    const label = n.endsWith('?') ? tx('SY_OPTIONAL_PART', partName(m)) : partName(m);
    return <span className="sy-part" key={m.id} data-part={m.id}>{label} · {m.installed ? (m.disk > 0 ? tx('SY_DISK_MB', m.disk) : tx('AVAILABLE')) : tx('SY_NOT_DOWNLOADED')}
      {m.installed ? m.removable && <button type="button" className="pick" disabled={parts.job.busy} aria-label={named(tx('DELETE'), partName(m) + ' · ' + f.name)} onClick={() => parts.remove(m)}>{tx('DELETE')}</button>
        : <button type="button" className="pick" disabled={parts.job.busy} aria-label={named(tx('DOWNLOAD'), partName(m) + ' · ' + f.name)} onClick={() => needs(m.id, () => {})}>{tx('DOWNLOAD')}</button>}</span>; };
  const turn = (ids, on) => setHidden(on ? hidden.filter(x => !ids.includes(x)) : [...new Set([...hidden, ...ids])]);
  const row = f => <div className="voice-item feat" key={f.id}>
    {isFixed(f) ? <span className="sy-name">{f.name}</span>
      : <Check small checked={!hidden.includes(f.id)} onChange={on => turn([f.id], on)} data-feature={f.id}>{f.name}</Check>}
    <span className="hint">{f.short}</span>
    {isFixed(f) ? <span className="sy-lock">{tx('SY_ALWAYS_ON')}</span>
      : <button type="button" className="pick" disabled={hidden.includes(f.id)} aria-label={named(tx('OPEN'), f.name)} onClick={() => go(f.id)}>{tx('OPEN')}</button>}
    {f.needs?.length > 0 && parts.list && <span className="hint sy-needs" data-needs={f.id}>{tx('SY_NEEDS_PARTS')} {f.needs.map(n => need(n, f))}</span>}</div>;
  return <Card title={tx('MODULES_AND_FEATURES')} id="features">
    {MODULES.map(usable).map(m => {
      const st = state(m, hidden), [on, all] = count(m, hidden);
      if (!all) return null;
      return <div className="mod" key={m.id}>
        <div className="sy-par"><label className="chk"><input type="checkbox" checked={st === 'on'} ref={el => { if (el) el.indeterminate = st === 'mixed'; }} onChange={() => setHidden(turnParent(m, st !== 'on', hidden))} data-module={m.id} data-state={st} /> {m.name}</label>
          <span className="sy-st">{st === 'on' ? tx('SY_ON') : st === 'off' ? tx('SY_OFF') : tx('SY_ON_COUNT', on, all)}</span></div>
        {m.children ? m.children.map(c => c.features.map(row)) : null}
        {m.features.map(row)}
      </div>;
    })}
    <PartsDone parts={parts} />
    <Leftovers parts={parts} />
    <p className="hint">{tx('TURNING_OFF_ONLY_HIDES_TAB_BROWSER')}</p>
  </Card>;
}

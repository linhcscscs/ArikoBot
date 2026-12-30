/* Post targets: platform selection, per-platform limit counters, schedule time, privacy and submit. */
import { tx, named } from '../../../i18n/core.js';
import { Field, Select, Text, Check, Msg, Button } from '../../../components/ui.jsx';
import { PLATFORMS } from '../social.js';

/* "12/100", red when over; the unit follows a count in bytes */
const Count = ({ c, label, unit = '' }) => <span className={c.over ? 'warn' : ''} style={c.over ? { fontWeight: 600 } : undefined}>{label} {c.used}/{c.max}{unit}</span>;

export default function PostTargets({ v, set, rows, onlyYT, submit, msg }) {
  return <>
    <div className="checks" style={{ marginTop: 12 }}>{Object.entries(PLATFORMS).map(([k, n]) =>
      <Check key={k} checked={v.to.includes(k)} onChange={on => set('to')(on ? [...v.to, k] : v.to.filter(x => x !== k))}>{n}</Check>)}</div>
    <div id="po-limits" style={{ marginTop: 8 }}>{rows.filter(r => r.c).map(r => <p key={r.p} className="hint" style={{ margin: '2px 0' }}>{named(<b>{PLATFORMS[r.p]}</b>, <>
      {r.c.title && <><Count c={r.c.title} label={tx('TITLE')} /> · </>}
      <Count c={r.c.description} label={r.l.hasTitle ? tx('DESCRIPTION') : tx('TEXT_WITH_TITLE_ON_TOP')} unit={r.c.description.bytes ? ' B' : ''} />
      {r.l.tags > 0 && <> · <Count c={r.c.tags} label={tx('HASHTAGS')} /></>}{r.status === 'added' && <> · {tx('DISCLOSURE_ADDED')}</>}</>)}</p>)}</div>
    <div className="grid" style={{ marginTop: 10 }}>
      <Field label={tx('POST_TIME_EMPTY_NOW')}><Text type="datetime-local" value={v.when} onChange={set('when')} /></Field>
      <Field label={tx('VISIBILITY_YOUTUBE')}><Select value={v.privacy} onChange={set('privacy')} options={[['public', tx('PUBLIC')], ['unlisted', tx('UNLISTED')], ['private', tx('PRIVATE')]]} /></Field>
    </div>
    <div className="checks" style={{ marginTop: 10 }}>
      <Check checked={v.synthetic} onChange={set('synthetic')}>{tx('CONTAINS_AI_GENERATED_VOICE_VISUALS_DECLARED')}</Check>
      <Check checked={v.kids} onChange={set('kids')}>{tx('MADE_FOR_KIDS_2')}</Check>
      {onlyYT && v.when && <Check checked={v.upNow} onChange={set('upNow')}>{tx('UPLOAD_NOW_SCHEDULE_YOUTUBE')}</Check>}
    </div>
    <Button variant="primary" id="po-go" style={{ marginTop: 12 }} onClick={submit}>{tx('SCHEDULE')}</Button>
    <Msg msg={msg} />
    <p className="hint">{v.upNow && onlyYT && v.when ? tx('UPLOAD_NOW_SCHEDULE_YOUTUBE_HINT') : tx('SCHEDULE_RUN_BY_APP_MACHINE_MUST')}</p>
  </>;
}

/* What one person or one Discord role gets on top of chatting. A right the agent itself lacks cannot be ticked. */
import { tx, named } from '../../../../i18n/core.js';
import { SECTIONS } from '../../../../lib/sections.js';

export default function Rights({ who, value, agent, onChange }) {
  const box = (label, checked, patch, off) => <label key={label} title={off ? tx('AGENT_DOES_NOT_HAVE_PERMISSION_YET') : undefined} style={{ display: 'inline-block', marginRight: 12 }}>
    <input type="checkbox" aria-label={named(label, who)} checked={checked} disabled={off && !checked} onChange={e => onChange(patch(e.target.checked))} /> {label}</label>;
  const sections = value.sections || [];
  return <>
    {box(tx('READ_MEMORY'), !!value.readNotes, v => ({ readNotes: v }), !agent?.canSearch)}
    {box(tx('STRONG_MODEL'), !!value.strongModel, v => ({ strongModel: v }), !agent?.autoModel)}
    {SECTIONS.map(([k, label]) => box(label, sections.includes(k), v => ({ sections: v ? [...sections, k] : sections.filter(x => x !== k) }), !(agent?.sections || []).includes(k)))}
  </>;
}

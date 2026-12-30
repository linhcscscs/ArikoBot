import { tx, named } from '../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { download } from '../../lib/api.js';
import { ROLES, MAX, MAX_SKILLS, allSkills, cleanSkills } from '../../lib/skills.js';
import { Card, Field, Select, Text, Area, SkillSelect, Msg } from '../../components/ui.jsx';

const EMPTY = { id: '', name: '', role: 'subtitle', text: '' };

export default function SkillsPage() {
  const { skills, setSkills, draft, patchDraft } = useApp();
  const [form, setForm] = useState(EMPTY);
  const [msg, setMsg] = useState(null);
  const name = useRef(null);
  const set = k => value => setForm(f => ({ ...f, [k]: value }));

  useEffect(() => { // handed over by the marketplace tab
    if (!draft.editSkill) return;
    setForm({ ...EMPTY, ...draft.editSkill });
    setMsg({ ok: true, text: tx('READ_OVER_SHORTEN_IF_NEEDED_THEN') });
    patchDraft({ editSkill: null });
  }, [draft.editSkill, patchDraft]);

  /* more than the limit would be cut off at the next start */
  // edit: my packs -> my packs; applied to the list the app has now (a pack added in another window stays)
  const keep = edit => { if (edit(skills.mine).length > MAX_SKILLS) throw new Error(tx('AT_MOST_SKILLS', MAX_SKILLS)); setSkills(d => ({ ...d, mine: edit(d.mine).slice(0, MAX_SKILLS) })); };
  const save = () => {
    const text = form.text.trim();
    if (text.length > MAX) return setMsg({ text: tx('CHARACTERS_LONG_MAX_PLEASE_SHORTEN', text.length, MAX) });
    const [skill] = cleanSkills([{ ...form, id: form.id || Date.now().toString(36), name: form.name.trim(), text }]);
    if (!skill?.name) return setMsg({ text: tx('ENTER_A_NAME_AND_CONTENT') });
    try { keep(mine => [...mine.filter(x => x.id !== skill.id), skill]); } catch (e) { return setMsg({ text: e.message }); }
    setForm({ ...EMPTY, role: skill.role });
    setMsg({ ok: true, text: tx('SAVED') });
  };
  const importFile = async e => {
    const file = e.target.files[0]; e.target.value = '';
    if (!file) return;
    try {
      const add = cleanSkills(JSON.parse(await file.text()));
      if (!add.length) throw new Error(tx('NO_VALID_SKILL'));
      keep(mine => [...mine.filter(x => !add.some(y => y.id === x.id)), ...add]);
      setMsg({ ok: true, text: tx('IMPORTED_SKILLS_READ_THEIR_CONTENT_BEFORE', add.length) });
    } catch (er) { setMsg({ text: (tx('CANNOT_READ_FILE') + ' ') + er.message }); }
  };
  const edit = skill => { setForm(skill); setMsg(null); name.current?.focus(); };
  const remove = skill => { if (confirm((tx('DELETE_SKILL') + ' ') + skill.name + '?')) setSkills(d => ({ ...d, mine: d.mine.filter(x => x.id !== skill.id) })); };

  return <>
    <Card title={tx('DEFAULT_SKILL_PER_POSITION')}>
      <p className="hint">{tx('SKILL_SET_INSTRUCTIONS_SENT_ALONG_THIRD')}</p>
      <div className="grid" id="sk-def">{Object.entries(ROLES).map(([role, label]) => <Field key={role} label={label}>
        <SkillSelect role={role} onChange={id => setSkills(d => ({ ...d, def: { ...d.def, [role]: id } }))} /></Field>)}</div>
    </Card>
    <Card title={tx('ADD_EDIT_SKILL')}>
      <div className="grid">
        <Field label={tx('NAME')}><input type="text" id="sk-name" ref={name} maxLength="60" value={form.name} onChange={e => set('name')(e.target.value)} /></Field>
        <Field label={tx('POSITION')}><Select value={form.role} onChange={set('role')} options={Object.entries(ROLES)} /></Field>
      </div>
      <label className="f" htmlFor="sk-text" style={{ marginTop: 12 }}>{tx('INSTRUCTION_CONTENT_MAX_CHARACTERS', MAX)}</label><Area id="sk-text" rows="8" value={form.text} onChange={set('text')} />
      <button type="button" className="go" id="sk-save" style={{ marginTop: 12 }} onClick={save}>{tx('SAVE_SKILL')}</button><Msg msg={msg} />
      <label className="f" htmlFor="sk-import" style={{ marginTop: 12 }}>{tx('IMPORT_SKILL_PACK_JSON')}</label><input type="file" id="sk-import" accept=".json,application/json" onChange={importFile} />
      <button type="button" className="pick" style={{ marginTop: 10 }} onClick={() => download('skills.json', JSON.stringify(skills.mine, null, 1))}>{tx('EXPORT_MY_SKILLS')}</button>
    </Card>
    <Card title={tx('SKILL_LIST')}>
      <div id="sk-list">{allSkills(skills).map(x => <div className="voice-item" key={x.id}>
        <div><b translate={x.builtin ? undefined : 'no'}>{x.name}</b> <span className="hint">{ROLES[x.role]}{x.builtin && ' ' + tx('BUILT_IN')}</span><div className="hint" translate={x.builtin ? undefined : 'no'}>{x.text}</div></div>
        <div>{x.builtin ? <button type="button" className="pick" aria-label={named(tx('COPY_TO_EDIT'), x.name)} onClick={() => edit({ ...x, id: '', name: x.name + (' ' + tx('MY_COPY')) })}>{tx('COPY_TO_EDIT')}</button>
          : <><button type="button" className="pick" aria-label={named(tx('EDIT'), x.name)} onClick={() => edit(x)}>{tx('EDIT')}</button> <button type="button" className="pick" aria-label={named(tx('DELETE'), x.name)} onClick={() => remove(x)}>{tx('DELETE')}</button></>}</div></div>)}</div>
    </Card>
  </>;
}

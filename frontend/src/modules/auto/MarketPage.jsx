/* Skill marketplace: the vendors' own public repositories only. SKILL.md is read and shown; nothing else is downloaded or run. */
import { tx } from '../../i18n/core.js';
import { useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { ROLES, MAX } from '../../lib/skills.js';
import { Card, Field, Select, Text, Msg } from '../../components/ui.jsx';

const SOURCES = { 'anthropics/skills': 'Anthropic', 'openai/skills': 'OpenAI', 'google-gemini/gemini-skills': 'Google Gemini', 'microsoft/skills': 'Microsoft', 'huggingface/skills': 'Hugging Face' };
const raw = (repo, path) => `https://raw.githubusercontent.com/${repo}/HEAD/${path.split('/').map(encodeURIComponent).join('/')}`;
const folder = path => path.split('/').slice(0, -1).map(encodeURIComponent).join('/');

async function listSkills(repo) {
  const r = await fetch(`https://api.github.com/repos/${repo}/git/trees/HEAD?recursive=1`);
  if (!r.ok) throw new Error(r.status === 403 || r.status === 429 ? tx('GITHUB_RATE_LIMITS_REQUESTS_60_PER') : (tx('GITHUB_RETURNED') + ' ') + r.status);
  return (await r.json()).tree.filter(x => x.type === 'blob' && /(^|\/)SKILL\.md$/.test(x.path))
    .map(x => ({ path: x.path, size: x.size, name: x.path.split('/').slice(-2)[0] })).sort((a, b) => a.name.localeCompare(b.name));
}

/* front matter "name" / "description" (possibly folded over lines) and the instructions after it */
function parseSkill(source, fallback) {
  const full = source.replace(/\r/g, '');
  const front = /^---\n([\s\S]*?)\n---\n?/.exec(full);
  const field = k => ((front && new RegExp(`^${k}:[ \\t]*(.*(?:\\n[ \\t]+.*)*)`, 'm').exec(front[1])?.[1]) || '')
    .replace(/^[>|]-?/, '').replace(/\s+/g, ' ').trim().replace(/^["']|["']$/g, '');
  return { name: field('name') || fallback, description: field('description'), text: full.slice(front ? front[0].length : 0).trim() };
}

export default function MarketPage() {
  const { patchDraft, go } = useApp();
  const [repo, setRepo] = useState('anthropics/skills');
  const [q, setQ] = useState('');
  const [lists, setLists] = useState({});
  const [view, setView] = useState(null);
  const [role, setRole] = useState('subtitle');
  const [msg, setMsg] = useState(null);
  const current = useRef(repo);
  const asked = useRef(0); // only the last preview asked for is shown

  const show = async name => {
    setMsg(null);
    if (lists[name]) return;
    try { const items = await listSkills(name); setLists(l => ({ ...l, [name]: items })); }
    catch (e) { if (current.current === name) setMsg({ text: e.message }); }
  };
  const changeRepo = name => { current.current = name; asked.current++; setRepo(name); setView(null); show(name); };
  const preview = async path => {
    const n = ++asked.current;
    try {
      const r = await fetch(raw(repo, path));
      if (!r.ok) throw new Error((tx('GITHUB_RETURNED') + ' ') + r.status);
      const text = await r.text();
      if (n === asked.current) setView({ ...parseSkill(text, path.split('/').slice(-2)[0]), link: `https://github.com/${repo}/tree/HEAD/${folder(path)}` });
    } catch (e) { if (n === asked.current) setMsg({ text: e.message }); }
  };
  const use = () => { patchDraft({ editSkill: { name: view.name, role, text: view.text } }); go('skills'); };
  const items = lists[repo]?.filter(x => x.path.toLowerCase().includes(q.trim().toLowerCase()));

  return <>
    <Card title={tx('OFFICIAL_SKILL_STORE')}>
      <div className="grid" style={{ gridTemplateColumns: 'repeat(auto-fit,minmax(min(320px,100%),1fr))' }}>{/* room for a source with its address */}
        <Field label={tx('SOURCE')}><Select value={repo} onChange={changeRepo} options={Object.entries(SOURCES).map(([r, n]) => [r, `${n} (github.com/${r})`])} /></Field>
        <Field label={tx('FILTER_BY_NAME')}><Text value={q} onChange={setQ} placeholder="writing, brand, seo…" /></Field>
      </div>
      <button type="button" className="go" id="mk-load" style={{ marginTop: 12 }} onClick={() => show(repo)}>{tx('VIEW_LIST')}</button><Msg msg={msg} />
      <p className="hint">{tx('ONLY_CONNECTS_PUBLIC_REPOSITORIES_RUN_BY')}</p>
    </Card>
    {view && <Card>
      <h3 id="mk-title" translate="no">{view.name}</h3><p translate="no" className="hint">{view.description}</p>
      <pre translate="no" style={{ whiteSpace: 'pre-wrap', maxHeight: 320, overflow: 'auto', background: 'var(--bg)', border: '1px solid var(--line)', borderRadius: 8, padding: 10, fontSize: 12.5 }}>{view.text}</pre>
      <p className="hint">{tx('CHARACTERS', view.text.length, view.text.length > MAX && ' ' + tx('LONGER_THAN_SHORTEN_BEFORE_SAVING', MAX), <a href={view.link} target="_blank" rel="noopener noreferrer" style={{ color: 'var(--accent)' }}>{tx('VIEW_SOURCE_AND_LICENSE')}</a>)}</p>
      <label className="f" htmlFor="mk-role">{tx('USED_FOR_POSITION')}</label><Select id="mk-role" value={role} onChange={setRole} options={Object.entries(ROLES)} />
      <button type="button" className="go" id="mk-use" style={{ marginTop: 12 }} onClick={use}>{tx('PUT_INTO_THE_SKILL_EDITOR')}</button>
    </Card>}
    <Card title={tx('LIST')}>
      <div id="mk-list">{!items ? <p className="hint">{tx('CHOOSE_SOURCE_THEN_CLICK_VIEW_LIST')}</p> : !items.length ? <p className="hint">{tx('NO_MATCHING_SKILL')}</p>
        : items.map(x => <div className="voice-item" key={x.path}><div><b translate="no">{x.name}</b> <span className="hint">{x.path} · {Math.ceil(x.size / 1000)} KB</span></div>
          <button type="button" className="pick" data-path={x.path} aria-label={tx('VIEW') + ' ' + x.name} onClick={() => preview(x.path)}>{tx('VIEW')}</button></div>)}</div>
    </Card>
  </>;
}

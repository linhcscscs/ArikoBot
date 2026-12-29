/* Hướng dẫn: the tasks on the left under their group headings, the chosen task's numbered steps with a picture each on the right.
   Each task is a link (#guide/<id>), so other pages can point to one and Back / Forward move between them. */
import { tx } from '../../../i18n/core.js';
import { useEffect, useState } from 'react';
import { TASKS, GROUPS, picture } from './guide.js';
import '../home.css';

const fromHash = () => TASKS.find(t => location.hash === '#guide/' + t.id)?.id;

export default function GuidePage() {
  const [id, setId] = useState(() => fromHash() || TASKS[0].id);
  useEffect(() => {
    const follow = () => { const found = fromHash(); if (found) setId(found); };
    window.addEventListener('popstate', follow);
    window.addEventListener('hashchange', follow);
    return () => { window.removeEventListener('popstate', follow); window.removeEventListener('hashchange', follow); };
  }, []);
  // another task picked far down a long one: start at its title, not in the middle of its steps
  useEffect(() => { const h = document.getElementById('gd-title'); if (h.getBoundingClientRect().top < 96) h.scrollIntoView(); }, [id]);
  const task = TASKS.find(t => t.id === id);
  const title = tx(task.title);
  return <div className="gd">
    <nav className="gd-nav" aria-label={tx('GD_TASKS')}>{GROUPS.map(g => <section key={g} aria-labelledby={'gd-' + g}>
      <h3 id={'gd-' + g}>{tx(g)}</h3>
      <ul className="gd-tasks">{TASKS.filter(t => t.group === g).map(t =>
        <li key={t.id}><a href={'#guide/' + t.id} aria-current={t.id === id ? 'true' : undefined}>{tx(t.title)}</a></li>)}</ul>
    </section>)}</nav>
    <article className="gd-body" aria-labelledby="gd-title">
      <h3 id="gd-title">{title}</h3>
      <p className="hint">{tx(task.intro)}</p>
      <ol className="gd-steps">{task.steps.map(([code, shot], i) => { const src = picture(shot); return <li key={code}>
        <p>{tx(code)}</p>
        {src && <img src={src} alt={tx('GD_SHOT_ALT', i + 1, title)} loading="lazy" decoding="async" onError={e => { e.currentTarget.hidden = true; }} />}
      </li>; })}</ol>
    </article>
  </div>;
}

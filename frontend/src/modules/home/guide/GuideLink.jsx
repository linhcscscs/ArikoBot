/* "See the guide" in a page's header: opens the guide at the task that explains the page. */
import { tx } from '../../../i18n/core.js';
import { TASKS, PAGE_TASK } from './guide.js';
import '../home.css';

export default function GuideLink({ page }) {
  const task = TASKS.find(t => t.id === PAGE_TASK[page]);
  if (!task) return null;
  // the link goes away with the page it was on: the focus waits at the top of the guide
  return <a className="gd-link" href={'#guide/' + task.id} title={tx(task.title)}
    onClick={e => { if (!e.ctrlKey && !e.metaKey && !e.shiftKey) document.getElementById('main').focus({ preventScroll: true }); }}>{tx('GD_OPEN')}<span className="hm-sr">: {tx(task.title)}</span></a>;
}

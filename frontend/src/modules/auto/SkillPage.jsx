/* Skill: my skills and the store as two tabs of one page. The tab follows the address: #skills is Mine, #market the store
   (`market` stays a page id for stored switches and old links, see tabOf in index.js). Both tabs stay mounted so a draft survives. */
import { tx } from '../../i18n/core.js';
import { useApp } from '../../state/AppContext.jsx';
import Tabs from '../../components/Tabs.jsx';
import SkillsPage from './SkillsPage.jsx';
import MarketPage from './MarketPage.jsx';

export default function SkillPage() {
  const { tab, hidden, go } = useApp();
  const tabs = [['mine', tx('SKILL_TAB_MINE')], ...(hidden.includes('market') ? [] : [['market', tx('SKILL_TAB_MARKET')]])];
  const on = tab === 'market' && tabs.length > 1 ? 'market' : 'mine';
  return <Tabs id="sk" label={tx('SKILL_TABS')} tabs={tabs} on={on} setOn={k => go(k === 'market' ? 'market' : 'skills')}>
    <div hidden={on !== 'mine'}><SkillsPage /></div>
    <div hidden={on !== 'market'}><MarketPage /></div>
  </Tabs>;
}

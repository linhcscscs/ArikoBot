import { tx } from '../../i18n/core.js';
import OverviewPage from './overview/OverviewPage.jsx';
import HistoryPage from './jobs/HistoryPage.jsx';
import GuidePage from './guide/GuidePage.jsx';

/* Trang chủ: where the user starts and where the work shows up. Both pages are always on the list of the shell
   (home is fixed in lib/features.js; the jobs page can be hidden like before). */
export default {
  id: 'home', name: tx('HM_NAME'),
  icon: 'M4 11l8-7 8 7M6 10v10h4v-6h4v6h4V10',
  features: [
    { id: 'home', name: tx('OVERVIEW'), Page: OverviewPage, about: tx('HM_ABOUT'), short: tx('HM_SHORT'), fixed: true },
    { id: 'history', name: tx('TASK'), Page: HistoryPage, about: tx('PAST_JOBS_AND_RESULT_FILES'), short: tx('PAST_JOBS') },
    { id: 'guide', name: tx('GD_NAME'), Page: GuidePage, about: tx('GD_ABOUT'), short: tx('GD_SHORT') },
  ],
};

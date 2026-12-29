import { tx } from '../../i18n/core.js';
import PostPage from './PostPage.jsx';
import ConnectPage from './ConnectPage.jsx';
import AffiliatePage from './AffiliatePage.jsx';
import CrawlPage from './CrawlPage.jsx';
import CalendarPage from './CalendarPage.jsx';
import StatsPage from './StatsPage.jsx';
import ProductsPage from './ProductsPage.jsx';
import ProductVideoPage from './ProductVideoPage.jsx';
import BioPage from './BioPage.jsx';
import LedgerPage from './LedgerPage.jsx';

/* Đăng bài: each child is a group of the column, { section } labels the group after it. */
export default {
  id: 'share', name: tx('POST'),
  icon: 'M21 3 3 11l7 3 3 7zM10 14l5-5',
  children: [
    { section: tx('POST') },
    { features: [
      { id: 'post', name: tx('POSTING_SCHEDULE'), Page: PostPage, about: tx('SCHEDULE_VIDEO_POSTS_CONNECTED_CHANNELS'), short: tx('SOCIAL_POSTING') },
      { id: 'calendar', name: tx('CAL_TITLE'), Page: CalendarPage, about: tx('CAL_ABOUT'), short: tx('CAL_SHORT') },
      { id: 'connect', name: tx('CONNECT_ACCOUNT'), Page: ConnectPage, about: tx('CONNECT_SOCIAL_MEDIA_ACCOUNTS_POST'), short: tx('SOCIAL_MEDIA_ACCOUNTS') },
      { id: 'stats', name: tx('POST_STATS'), Page: StatsPage, about: tx('POST_STATS_ABOUT'), short: tx('POST_STATS_SHORT') },
    ] },
    { section: tx('AFFILIATE') },
    { features: [
      { id: 'products', name: tx('PRODUCTS_BOOK'), Page: ProductsPage, about: tx('PRODUCTS_ABOUT'), short: tx('PRODUCTS_SHORT') },
      { id: 'aff', name: tx('AFFILIATE_LINK'), Page: AffiliatePage, about: tx('CREATE_AFFILIATE_MARKETING_LINK_FROM_PRODUCT'), short: tx('CREATE_MARKETING_LINK') },
      { id: 'pvideo', name: tx('PRODUCT_VIDEO'), Page: ProductVideoPage, about: tx('PRODUCT_VIDEO_ABOUT'), short: tx('PICTURES_TO_VIDEO') },
      { id: 'bio', name: tx('BIO_TITLE'), Page: BioPage, about: tx('BIO_ABOUT'), short: tx('BIO_SHORT') },
      { id: 'crawl', name: tx('DATA_COLLECTION'), Page: CrawlPage, about: tx('GET_TITLE_DESCRIPTION_PRICE_FROM_WEB'), short: tx('READ_WEB_PAGE') },
      { id: 'ledger', name: tx('LEDGER_TITLE'), Page: LedgerPage, about: tx('LEDGER_ABOUT'), short: tx('LEDGER_SHORT') },
    ] },
  ],
};

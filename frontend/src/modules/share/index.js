import { tx } from '../../i18n/core.js';

/* Đăng bài: each child is a group of the column, { section } labels the group after it. */
export default {
  id: 'share', name: tx('POST'),
  icon: 'M21 3 3 11l7 3 3 7zM10 14l5-5',
  children: [
    { section: tx('POST') },
    { features: [
      { id: 'post', name: tx('POSTING_SCHEDULE'), about: tx('SCHEDULE_VIDEO_POSTS_CONNECTED_CHANNELS'), short: tx('SOCIAL_POSTING') },
      { id: 'calendar', name: tx('CAL_TITLE'), about: tx('CAL_ABOUT'), short: tx('CAL_SHORT') },
      { id: 'connect', name: tx('CONNECT_ACCOUNT'), about: tx('CONNECT_SOCIAL_MEDIA_ACCOUNTS_POST'), short: tx('SOCIAL_MEDIA_ACCOUNTS') },
      { id: 'stats', name: tx('POST_STATS'), about: tx('POST_STATS_ABOUT'), short: tx('POST_STATS_SHORT') },
    ] },
    { section: tx('AFFILIATE') },
    { features: [
      { id: 'products', name: tx('PRODUCTS_BOOK'), about: tx('PRODUCTS_ABOUT'), short: tx('PRODUCTS_SHORT') },
      { id: 'aff', name: tx('AFFILIATE_LINK'), about: tx('CREATE_AFFILIATE_MARKETING_LINK_FROM_PRODUCT'), short: tx('CREATE_MARKETING_LINK') },
      { id: 'pvideo', name: tx('PRODUCT_VIDEO'), about: tx('PRODUCT_VIDEO_ABOUT'), short: tx('PICTURES_TO_VIDEO') },
      { id: 'bio', name: tx('BIO_TITLE'), about: tx('BIO_ABOUT'), short: tx('BIO_SHORT') },
      { id: 'crawl', name: tx('DATA_COLLECTION'), about: tx('GET_TITLE_DESCRIPTION_PRICE_FROM_WEB'), short: tx('READ_WEB_PAGE') },
      { id: 'ledger', name: tx('LEDGER_TITLE'), about: tx('LEDGER_ABOUT'), short: tx('LEDGER_SHORT') },
    ] },
  ],
};

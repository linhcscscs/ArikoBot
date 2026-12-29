import { tx } from '../../i18n/core.js';
import VideoPage from './VideoPage.jsx';
import ComicPage from './ComicPage.jsx';
import ScreenPage from './ScreenPage.jsx';
import LiveVoicePage from './LiveVoicePage.jsx';
import ThumbnailPage from './ThumbnailPage.jsx';
import ShortsPage from './ShortsPage.jsx';
import DownloadPage from '../share/DownloadPage.jsx';

/* Dịch: each child is a group of the column, { section } labels the group after it. Đọc kịch bản lives in voice/;
   Tải video keeps its file (and lang codes) in share/, the dictionary is global. */
export default {
  id: 'translate', name: tx('TRANSLATE'),
  icon: 'M4 5h16v11H10l-4 4v-4H4zM8 9h8M8 12h5',
  children: [
    { section: tx('VIDEO') },
    { features: [
      { id: 'video', name: tx('HM_KIND_VIDEO'), Page: VideoPage, about: tx('TRANSLATE_SUBTITLE_DUB_VIDEOS_AUDIO_FILES'), fixed: true, needs: ['gpu?', 'xtts?', 'vieneu?', 'vieneu-rust?', 'ocr?', 'separate?'] },
      { id: 'download', name: tx('DOWNLOAD_VIDEOS'), Page: DownloadPage, about: tx('DOWNLOAD_VIDEOS_ABOUT'), short: tx('DOWNLOAD_VIDEOS_SHORT') },
      { id: 'shorts', name: tx('SHORTS'), Page: ShortsPage, about: tx('SHORTS_ABOUT'), short: tx('SHORTS_SHORT') },
      { id: 'thumbnail', name: tx('THUMB_PICTURE'), Page: ThumbnailPage, about: tx('THUMB_ABOUT'), short: tx('THUMB_SHORT') },
    ] },
    { section: tx('IMAGE') },
    { features: [
      { id: 'comic', name: tx('IMAGE_TRANSLATION'), Page: ComicPage, about: tx('TRANSLATE_TEXT_IMAGES_PUT_BACK_PLACE'), short: tx('TRANSLATE_IMAGES_CBZ'), needs: ['ocr?', 'lama?', 'manga?'] },
    ] },
    { section: tx('LIVE') },
    { features: [
      { id: 'screen', name: tx('SCREEN_TRANSLATION'), Page: ScreenPage, about: tx('TRANSLATES_TEXT_CURRENTLY_SCREEN_ALMOST_INSTANTLY'), short: tx('LIVE'), needs: ['ocr?'] },
      { id: 'live', name: tx('VOICE_TRANSLATION'), Page: LiveVoicePage, about: tx('LISTENS_MICROPHONE_COMPUTERS_SOUND_TRANSLATES_AT'), short: tx('LIVE'), needs: ['gpu?'] },
    ] },
  ],
};

import { tx } from '../../i18n/core.js';

/* Dịch: each child is a group of the column, { section } labels the group after it. Đọc kịch bản lives in voice/;
   Tải video keeps its file (and lang codes) in share/, the dictionary is global. */
export default {
  id: 'translate', name: tx('TRANSLATE'),
  icon: 'M4 5h16v11H10l-4 4v-4H4zM8 9h8M8 12h5',
  children: [
    { section: tx('VIDEO') },
    { features: [
      { id: 'video', name: tx('HM_KIND_VIDEO'), about: tx('TRANSLATE_SUBTITLE_DUB_VIDEOS_AUDIO_FILES'), fixed: true, needs: ['gpu?', 'xtts?', 'vieneu?', 'vieneu-rust?', 'ocr?', 'separate?'] },
      { id: 'download', name: tx('DOWNLOAD_VIDEOS'), about: tx('DOWNLOAD_VIDEOS_ABOUT'), short: tx('DOWNLOAD_VIDEOS_SHORT') },
      { id: 'shorts', name: tx('SHORTS'), about: tx('SHORTS_ABOUT'), short: tx('SHORTS_SHORT') },
      { id: 'thumbnail', name: tx('THUMB_PICTURE'), about: tx('THUMB_ABOUT'), short: tx('THUMB_SHORT') },
    ] },
    { section: tx('IMAGE') },
    { features: [
      { id: 'comic', name: tx('IMAGE_TRANSLATION'), about: tx('TRANSLATE_TEXT_IMAGES_PUT_BACK_PLACE'), short: tx('TRANSLATE_IMAGES_CBZ'), needs: ['ocr?', 'lama?', 'manga?'] },
    ] },
    { section: tx('LIVE') },
    { features: [
      { id: 'screen', name: tx('SCREEN_TRANSLATION'), about: tx('CAP_SCREEN_ABOUT'), short: tx('CAP_TAB_CAPTURE'), needs: ['ocr?'] },
      { id: 'live', name: tx('VOICE_TRANSLATION'), about: tx('LISTENS_MICROPHONE_COMPUTERS_SOUND_TRANSLATES_AT'), short: tx('LIVE'), needs: ['gpu?'] },
    ] },
  ],
};

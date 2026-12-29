import { tx } from '../../i18n/core.js';
import VoicePage from './VoicePage.jsx';
import LibraryPage from './LibraryPage.jsx';
import ScriptPage from './script/ScriptPage.jsx';
import ChangerPage from './changer/ChangerPage.jsx';
import SoundPage from './changer/SoundPage.jsx';

/* Giọng: the reading voices and the voice changer under one parent (docs/design/ui-mockup-c.md). Each child is a group of
   the column; { section } labels the group after it. The page files live in this folder. */
export default {
  id: 'voice', name: tx('VOICE'),
  icon: 'M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3zM5 11a7 7 0 0 0 14 0M12 18v3',
  children: [
    { features: [
      { id: 'library', name: tx('VOICE_LIBRARY'), Page: LibraryPage, about: tx('DOWNLOAD_ADD_MANAGE_READING_VOICES'), short: tx('DOWNLOAD_PIPER_VOICE') },
      { id: 'voice', name: tx('CREATE_VOICE'), Page: VoicePage, about: tx('RECORD_EXTRACT_VOICE_FROM_VIDEO_REUSE'), short: tx('TRAIN_VOICE_FROM_A_RECORDING'), needs: ['xtts?', 'vieneu?', 'separate?'] },
      { id: 'script', name: tx('READ_SCRIPT'), Page: ScriptPage, about: tx('READ_SINGLE_MULTI_ROLE_SCRIPTS_INTO'), short: tx('MULTIPLE_ROLES_TO_WAV'), needs: ['xtts?', 'vieneu?', 'vieneu-rust?'] },
    ] },
    { section: tx('VOICE_CHANGER') },
    { features: [
      { id: 'changer', name: tx('LIVE_VOICE_CHANGER'), Page: ChangerPage, about: tx('CHANGE_VOICE_REAL_TIME_USE_DISCORD'), short: tx('LIVE') },
      { id: 'sounds', name: tx('SOUNDS_AND_SHORTCUTS'), Page: SoundPage, about: tx('CHANGE_VOICE_FILE_PLAY_SOUND_EFFECTS'), short: tx('FILE_SOUNDBOARD') },
    ] },
  ],
};

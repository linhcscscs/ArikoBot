import { tx } from '../../i18n/core.js';
import AppearancePage from './appearance/AppearancePage.jsx';
import TranslationPage from './translation/TranslationPage.jsx';
import FeaturesPage from './features/FeaturesPage.jsx';
import MachinePage from './machine/MachinePage.jsx';

/* Four child pages, all fixed. 'settings' keeps its old id: it is the first page, with the theme and language. */
export default {
  id: 'system', name: tx('SYSTEM'),
  icon: 'M4 7h9M19 7h1M4 17h1M11 17h9M16 4v6M8 14v6',
  children: [
    { features: [{ id: 'settings', name: tx('SY_APPEARANCE'), Page: AppearancePage, about: tx('SY_APPEARANCE_ABOUT'), fixed: true }] },
    { features: [{ id: 'translation', name: tx('SY_TRANSLATION'), Page: TranslationPage, about: tx('SY_TRANSLATION_ABOUT'), fixed: true }] },
    { features: [{ id: 'features', name: tx('SY_FEATURES'), Page: FeaturesPage, about: tx('SY_FEATURES_ABOUT'), fixed: true }] },
    { features: [{ id: 'machine', name: tx('SY_MACHINE'), Page: MachinePage, about: tx('SY_MACHINE_ABOUT'), fixed: true }] },
  ],
};

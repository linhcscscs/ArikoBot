import { tx } from '../i18n/core.js';
export const LANGS = [['vi',tx('VIETNAMESE')],['en','English'],['ja','日本語'],['zh','中文'],['ko','한국어'],['fr','Français'],['de','Deutsch'],['es','Español'],['pt',tx('PORTUGUES')],['it','Italiano'],['ru','Русский'],['uk','Українська'],['pl','Polski'],['cs','Čeština'],['nl','Nederlands'],['sv','Svenska'],['tr','Türkçe'],['ar','العربية'],['he','עברית'],['hi','हिन्दी'],['th','ไทย'],['id','Bahasa Indonesia'],['ms','Bahasa Melayu'],['fa','فارسی'],['el','Ελληνικά'],['hu','Magyar'],['ro',tx('ROMANA')],['fi','Suomi'],['da','Dansk'],['no','Norsk']];
export const SRC_LANGS = [['', tx('AUTO_DETECT')], ...LANGS];
export const COMIC_LANGS = LANGS.map(([c, n]) => [c, { ja: '日本語 (manga)', ko: '한국어 (manhwa)', zh: '中文 (manhua)' }[c] || n]);
export const MODELS = ['tiny', 'base', 'small', 'medium', 'large-v3', 'turbo'].map(x => [x, x]);

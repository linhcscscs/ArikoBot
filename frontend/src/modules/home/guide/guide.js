/* The guide's tasks, in the order of the list; `group` is the heading they sit under. Each step is [text code, picture name]:
   the picture is shots/<name>.webp (Vietnamese) or shots/{en,zh}/<name>.webp, made by tools/guide-shots.js (one shot per name
   and language, in the page state the step describes).
   A name whose file is missing, or null, leaves the step as text only. Texts live in ../lang/{vi,en,zh}.json (GD_* codes).
   Deep link: #guide/<task id> (lowercase letters only: tools/guide-shots.js --check reads the ids). */
import { pick } from './picture.js';

// addresses only (no-inline: a small picture would sit in the script, in every language); the browser loads what a step shows
const FILES = import.meta.glob('./shots/**/*.webp', { eager: true, import: 'default', query: '?no-inline' });
export const picture = name => pick(FILES, name, document.documentElement.lang);

export const TASKS = [
  { id: 'video', group: 'GD_G_TRANSLATE', title: 'GD_VIDEO', intro: 'GD_VIDEO_INTRO', steps: [
    ['GD_VIDEO_1', 'video-open'], ['GD_VIDEO_2', 'video-source'], ['GD_VIDEO_3', 'video-lang'], ['GD_VIDEO_4', 'video-features'],
    ['GD_VIDEO_5', 'video-review'], ['GD_VIDEO_6', 'video-run'], ['GD_VIDEO_7', 'video-jobs']] },
  { id: 'download', group: 'GD_G_TRANSLATE', title: 'GD_DOWNLOAD', intro: 'GD_DOWNLOAD_INTRO', steps: [
    ['GD_DOWNLOAD_1', 'download-open'], ['GD_DOWNLOAD_2', 'download-paste'], ['GD_DOWNLOAD_3', null], ['GD_DOWNLOAD_4', 'download-list'],
    ['GD_DOWNLOAD_5', 'download-cookies'], ['GD_DOWNLOAD_6', null]] },
  { id: 'after', group: 'GD_G_TRANSLATE', title: 'GD_AFTER', intro: 'GD_AFTER_INTRO', steps: [
    ['GD_AFTER_1', 'after-open'], ['GD_AFTER_2', 'shorts-setup'], ['GD_AFTER_3', 'shorts-clips'], ['GD_AFTER_4', null],
    ['GD_AFTER_5', 'thumb-open'], ['GD_AFTER_6', 'thumb-text'], ['GD_AFTER_7', 'thumb-save']] },
  { id: 'voice', group: 'GD_G_TRANSLATE', title: 'GD_VOICE', intro: 'GD_VOICE_INTRO', steps: [
    ['GD_VOICE_1', 'voice-open'], ['GD_VOICE_2', 'voice-parts'], ['GD_VOICE_3', 'voice-record'], ['GD_VOICE_4', 'voice-name'],
    ['GD_VOICE_5', 'voice-dub'], ['GD_VOICE_6', 'video-run']] },
  { id: 'comic', group: 'GD_G_TRANSLATE', title: 'GD_COMIC', intro: 'GD_COMIC_INTRO', steps: [
    ['GD_COMIC_1', 'comic-open'], ['GD_COMIC_2', 'comic-kind'], ['GD_COMIC_3', 'comic-files'], ['GD_COMIC_4', 'comic-lang'],
    ['GD_COMIC_5', 'comic-run'], ['GD_COMIC_6', null]] },
  { id: 'post', group: 'GD_G_POST', title: 'GD_POST', intro: 'GD_POST_INTRO', steps: [
    ['GD_POST_1', 'post-connect'], ['GD_POST_2', 'post-template'], ['GD_POST_3', 'post-link'], ['GD_POST_4', 'post-form'],
    ['GD_POST_5', 'post-schedule']] },
  { id: 'calendar', group: 'GD_G_POST', title: 'GD_CALENDAR', intro: 'GD_CALENDAR_INTRO', steps: [
    ['GD_CALENDAR_1', 'calendar-grid'], ['GD_CALENDAR_2', 'calendar-day'], ['GD_CALENDAR_3', null], ['GD_CALENDAR_4', 'stats-table'],
    ['GD_CALENDAR_5', 'stats-perms'], ['GD_CALENDAR_6', null]] },
  { id: 'products', group: 'GD_G_POST', title: 'GD_PRODUCTS', intro: 'GD_PRODUCTS_INTRO', steps: [
    ['GD_PRODUCTS_1', 'products-form'], ['GD_PRODUCTS_2', null], ['GD_PRODUCTS_3', null], ['GD_PRODUCTS_4', 'products-import'],
    ['GD_PRODUCTS_5', null]] },
  { id: 'affkit', group: 'GD_G_POST', title: 'GD_AFFKIT', intro: 'GD_AFFKIT_INTRO', steps: [
    ['GD_AFFKIT_1', 'pvideo-pics'], ['GD_AFFKIT_2', 'pvideo-text'], ['GD_AFFKIT_3', 'bio-links'], ['GD_AFFKIT_4', 'bio-save'],
    ['GD_AFFKIT_5', 'ledger-form'], ['GD_AFFKIT_6', null]] },
  { id: 'flow', group: 'GD_G_AUTO', title: 'GD_FLOW', intro: 'GD_FLOW_INTRO', steps: [
    ['GD_FLOW_1', 'flow-open'], ['GD_FLOW_2', 'flow-blocks'], ['GD_FLOW_3', 'flow-wire'], ['GD_FLOW_4', 'flow-run'], ['GD_FLOW_5', 'flow-template']] },
  { id: 'channels', group: 'GD_G_AUTO', title: 'GD_CHANNELS', intro: 'GD_CHANNELS_INTRO', steps: [
    ['GD_CHANNELS_1', 'channels-open'], ['GD_CHANNELS_2', 'channels-add'], ['GD_CHANNELS_3', null], ['GD_CHANNELS_4', 'channels-videos'],
    ['GD_CHANNELS_5', null]] },
  { id: 'ai', group: 'GD_G_SYSTEM', title: 'GD_AI', intro: 'GD_AI_INTRO', steps: [
    ['GD_AI_1', 'ai-open'], ['GD_AI_2', 'ai-add'], ['GD_AI_3', null], ['GD_AI_4', 'ai-switch'], ['GD_AI_5', null]] },
  { id: 'parts', group: 'GD_G_SYSTEM', title: 'GD_PARTS', intro: 'GD_PARTS_INTRO', steps: [
    ['GD_PARTS_1', 'parts-gate'], ['GD_PARTS_2', 'parts-open'], ['GD_PARTS_3', 'parts-card'], ['GD_PARTS_4', 'parts-features']] },
  { id: 'backup', group: 'GD_G_SYSTEM', title: 'GD_BACKUP', intro: 'GD_BACKUP_INTRO', steps: [
    ['GD_BACKUP_1', 'parts-open'], ['GD_BACKUP_2', 'backup-export'], ['GD_BACKUP_3', 'backup-import'], ['GD_BACKUP_4', null]] },
  { id: 'update', group: 'GD_G_SYSTEM', title: 'GD_UPDATE', intro: 'GD_UPDATE_INTRO', steps: [
    ['GD_UPDATE_1', 'parts-open'], ['GD_UPDATE_2', 'update-card'], ['GD_UPDATE_3', 'update-dialog'], ['GD_UPDATE_4', null]] },
  { id: 'help', group: 'GD_G_SYSTEM', title: 'GD_HELP', intro: 'GD_HELP_INTRO', steps: [
    ['GD_HELP_1', 'help-errors'], ['GD_HELP_2', null], ['GD_HELP_3', 'help-retry'], ['GD_HELP_4', null], ['GD_HELP_5', null],
    ['GD_HELP_6', null], ['GD_HELP_7', null]] },
];

/* page id -> the task that explains it: the link in that page's header (GuideLink.jsx) */
export const PAGE_TASK = { history: 'help', video: 'video', download: 'download', shorts: 'after', thumbnail: 'after', comic: 'comic', voice: 'voice',
  workflow: 'flow', channels: 'channels', connect: 'post', aff: 'post', post: 'post', calendar: 'calendar', stats: 'calendar', products: 'products',
  pvideo: 'affkit', bio: 'affkit', ledger: 'affkit', translation: 'ai', features: 'parts', machine: 'parts' };

/* the headings of the list, in the order their first task appears */
export const GROUPS = [...new Set(TASKS.map(t => t.group))];

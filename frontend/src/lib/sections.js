/* The parts of the app an agent can be allowed to read; the keys are Agent.Sections on the server. */
import { tx } from '../i18n/core.js';
export const SECTIONS = [['jobs', tx('JOB_HISTORY')], ['voices', tx('VOICE_LIBRARY')], ['schedule', tx('POSTING_SCHEDULE')], ['affiliate', tx('AFFILIATE_LINK')], ['watch', tx('WATCHED_FOLDER')]];

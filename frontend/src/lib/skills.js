/* Skill packs: reusable instructions for the third-party AI, a default per place it is used, or picked by hand. */
import { tx } from '../i18n/core.js';
export const ROLES = { subtitle: tx('SUBTITLE_TRANSLATION'), crawl: tx('PROCESS_COLLECTED_DATA'), agent: tx('AGENT_STEP_IN_A_WORKFLOW') };
export const MAX = 8000; // the server accepts 8000 per agent step

export const BUILTIN = [
  ['b-sub-natural', 'subtitle', tx('NATURAL_SUBTITLES'), tx('EDIT_TRANSLATION_SOUND_AS_NATURAL_AS')],
  ['b-sub-tutorial', 'subtitle', tx('TUTORIAL_TECHNICAL_VIDEO'), tx('KEEP_TECHNICAL_TERMS_COMMAND_NAMES_BUTTON')],
  ['b-sub-film', 'subtitle', tx('MOVIES_DIALOGUE'), tx('CHOOSE_PRONOUNS_FIT_CHARACTERS_RELATIONSHIPS_KEEP')],
  ['b-crawl-caption', 'crawl', tx('SALES_CAPTION_WRITER'), tx('WRITE_3_4_SENTENCE_VIETNAMESE_CAPTION')],
  ['b-crawl-summary', 'crawl', tx('DATA_ANALYSIS'), tx('SUMMARIZE_PAGE_INTO_POINTS_MAIN_CONTENT')],
  ['b-crawl-seo', 'crawl', tx('SEO_SPECIALIST'), tx('SUGGEST_TITLE_UNDER_60_CHARACTERS_DESCRIPTION')],
  ['b-agent-editor', 'agent', tx('EDITOR'), tx('FIX_SPELLING_PUNCTUATION_AWKWARD_PHRASING_DO')],
  ['b-agent-friendly', 'agent', tx('FRIENDLY_VOICE'), tx('REWRITE_FRIENDLY_WARM_TONE_REFERRING_YOURSELF')],
].map(([id, role, name, text]) => ({ id, role, name, text, builtin: true }));

/* stored and imported packs are untrusted: keep only well-formed ones */
export const MAX_SKILLS = 100;
export const cleanSkills = list => {
  const seen = new Set();
  return (Array.isArray(list) ? list : [])
    .filter(x => x && ROLES[x.role] && typeof x.name === 'string' && typeof x.text === 'string' && x.text.trim())
    .slice(0, MAX_SKILLS)
    .map((x, i) => {
      let id = 'u-' + String(x.id || '').replace(/[^\w-]/g, '').replace(/^u-/, '');
      if (id === 'u-' || seen.has(id)) id = 'u-' + Date.now().toString(36) + '-' + i; // no id, or one used twice: its own
      seen.add(id);
      return { id, role: x.role, name: x.name.slice(0, 60), text: x.text.slice(0, MAX) };
    });
};

export function loadSkills() {
  let d = {};
  try { d = JSON.parse(localStorage.getItem('vt-skills')) || {}; } catch { /* damaged storage: start over */ }
  return { mine: cleanSkills(d.mine), def: d.def || {} };
}
export const allSkills = data => [...BUILTIN, ...data.mine];
export const skillText = (data, id) => allSkills(data).find(s => s.id === id)?.text || '';

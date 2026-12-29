import { tx } from '../../i18n/core.js';
import WorkflowPage from './WorkflowPage.jsx';
import ComposePage from './ComposePage.jsx';
import AnalyzePage from './AnalyzePage.jsx';
import WatchPage from './WatchPage.jsx';
import ChannelsPage from './ChannelsPage.jsx';
import AgentPage from './AgentPage.jsx';
import SkillPage from './SkillPage.jsx';

/* Tự động & AI: automation and the AI pages under one parent; the rail shows the short name. */
export default {
  id: 'auto', name: tx('AUTO_AI'), short: tx('AUTO_AI_SHORT'),
  icon: 'M4 4h6v6H4zM14 14h6v6h-6zM10 7h7v7',
  children: [
    { features: [
      { id: 'workflow', name: tx('WORKFLOW'), Page: WorkflowPage, about: tx('CONNECT_STEPS_INTO_PIPELINE_RUN_ONE'), short: tx('CONNECT_STEPS_BY_DRAG_DROP'), needs: ['xtts?', 'vieneu?', 'vieneu-rust?', 'ocr?', 'separate?', 'manga?'] },
      { id: 'compose', name: tx('COMPOSE'), Page: ComposePage, about: tx('COMPOSE_ABOUT'), short: tx('COMPOSE_SHORT') },
      { id: 'analyze', name: tx('ANALYZE'), Page: AnalyzePage, about: tx('ANALYZE_ABOUT'), short: tx('ANALYZE_SHORT') },
      { id: 'watch', name: tx('WATCHED_FOLDER'), Page: WatchPage, about: tx('NEW_FILES_WATCHED_FOLDER_PROCESSED_AUTOMATICALLY'), short: tx('WATCHED_FOLDER') },
      { id: 'channels', name: tx('CHANNEL_WATCH'), Page: ChannelsPage, about: tx('CHANNEL_WATCH_ABOUT'), short: tx('CHANNEL_WATCH_SHORT') },
    ] },
    { section: 'AI' },
    { features: [
      { id: 'agent', name: tx('AGENT'), Page: AgentPage, about: tx('APP_ASSISTANT_Q_MEMORY_OWN_SKILLS'), short: tx('ASSISTANT_WITH_ITS_OWN_DATA') },
      { id: 'skills', name: tx('BOT_TAB_SKILLS'), Page: SkillPage, about: tx('INSTRUCTIONS_EXTERNAL_AI_USES_EACH_POSITION'), short: tx('INSTRUCTIONS_FOR_AI') },
      { id: 'market', tabOf: 'skills', name: tx('SKILL_STORE'), about: tx('FIND_IMPORT_SKILLS_FROM_OFFICIAL_SOURCES'), short: tx('DOWNLOAD_READY_MADE_SKILLS') },
    ] },
  ],
};

/* The AI services that can be chosen. All but Anthropic take the OpenAI request shape; addresses and default
   models live in arikobot/refine.py and ArikoBot.Web/Crawler.cs (a test keeps the three in step). */
import { tx } from '../i18n/core.js';
export const PROVIDERS = [
  ['ollama', tx('OLLAMA_RUNS_LOCALLY_NO_KEY_NEEDED')], ['anthropic', 'Anthropic (Claude)'], ['openai', tx('OPENAI_COMPATIBLE')],
  ['gemini', 'Google Gemini'], ['qwen', 'Qwen (Alibaba)'], ['deepseek', 'DeepSeek'], ['kimi', 'Kimi (Moonshot)'], ['glm', 'GLM (Z.ai)'],
  ['mistral', 'Mistral'], ['groq', 'Groq'], ['xai', 'Grok (xAI)'], ['openrouter', 'OpenRouter'],
];

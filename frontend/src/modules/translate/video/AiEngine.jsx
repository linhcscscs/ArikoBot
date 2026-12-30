/* A step done by the AI account of General settings instead of this machine (videotranslator/ai_engines.py): the one
   sentence saying what leaves the machine and where. Every such choice is off by default; the job never falls back to local. */
import { tx } from '../../../i18n/core.js';
import { useApp } from '../../../state/AppContext.jsx';
import { PROVIDERS } from '../../../lib/providers.js';
import { Field, Text } from '../../../components/ui.jsx';

export const TRANSLATE_ENGINES = () => [['local', tx('TRANSLATE_ENGINE_LOCAL')], ['ai', tx('TRANSLATE_ENGINE_AI')]];

/* the provider's speech-to-text model, beside the choice of the API engine; empty = the provider's default */
export const AsrModel = ({ value, onChange }) => <Field label={tx('ASR_API_MODEL')}><Text id="v-asr-model" value={value || ''} onChange={onChange} maxLength="80" placeholder="whisper-1" /></Field>;

/* what: the thing sent, already in words (tx('AI_SENDS_...')) */
export function AiSends({ what }) {
  const { s } = useApp();
  if (!s.refine) return <p className="hint">{tx('AI_ENGINE_PICK_PROVIDER', <b>{tx('SY_TRANSLATION')}</b>)}</p>;
  const name = PROVIDERS.find(p => p[0] === s.refine)?.[1] || s.refine;
  return <p className="hint">{tx('AI_ENGINE_SENDS', what, s.rurl ? `${name} · ${s.rurl}` : name)}</p>;
}

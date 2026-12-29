import { tx } from '../../../i18n/core.js';
import { Card, Select } from '../../../components/ui.jsx';
import { LANGUAGES, language, chooseLanguage } from '../../../i18n/index.js';
import ThemeCard from '../settings/ThemeCard.jsx';
import NativeCard from '../settings/NativeCard.jsx';

export default function AppearancePage({ active }) {
  return <>
    <Card title={tx('INTERFACE_LANGUAGE')} id="language">
      <Select id="s-lang" aria-label={tx('INTERFACE_LANGUAGE')} value={language() || 'vi'} onChange={v => chooseLanguage(v).then(() => location.reload())} options={LANGUAGES.map(([c, name]) => [c, c === 'vi' ? tx('VIETNAMESE') : name])} />
    </Card>
    <ThemeCard />
    <NativeCard active={active} />
  </>;
}

import { tx } from '../../../i18n/core.js';
import { useEffect, useState } from 'react';
import { Card } from '../../../components/ui.jsx';
import { THEMES, theme, chooseTheme } from '../../../lib/theme.js';

export default function ThemeCard() {
  const [now, setNow] = useState(theme);
  useEffect(() => { const f = () => setNow(theme()); window.addEventListener('vt-theme', f); return () => window.removeEventListener('vt-theme', f); }, []);
  return <Card title={tx('THEME')} id="theme">
    <div className="themes">{THEMES.map(([id, name, colors]) =>
      <button type="button" key={id} id={'theme-' + id} className={'btn' + (id === now ? ' on' : '')} aria-pressed={id === now} onClick={() => { chooseTheme(id); setNow(id); }}>
        <i aria-hidden="true">{colors.map(c => <i key={c} style={{ background: c }} />)}</i><span>{tx(name)}</span>
      </button>)}</div>
  </Card>;
}

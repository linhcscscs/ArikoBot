/* The AI account in use, as one select: in the AI settings and, once there are two accounts to switch between, in the top bar. */
import { tx, named } from '../../../i18n/core.js';
import { useApp } from '../../../state/AppContext.jsx';
import { PROVIDERS } from '../../../lib/providers.js';
import { Select } from '../../../components/ui.jsx';

export const providerName = id => PROVIDERS.find(p => p[0] === id)?.[1] || id;
export const accountName = a => a.name || providerName(a.refine);

export default function AccountSwitch({ compact, ...rest }) {
  const { s, accounts, pickAccount } = useApp();
  if (compact && accounts.length < 2) return null;
  // a provider chosen without an account (an older page, an import) shows as it is, not as "not used"
  const loose = !s.racct && s.refine ? [['-', providerName(s.refine)]] : [];
  const now = accounts.find(a => a.id === s.racct), title = compact && now ? named(tx('ACC_SWITCH'), accountName(now)) : tx('ACC_SWITCH'); // the top bar cuts a long name
  return <Select value={s.racct || (loose.length ? '-' : '')} onChange={v => v !== '-' && pickAccount(v)} aria-label={tx('ACC_SWITCH')} title={title}
    options={[['', tx('DO_NOT_USE')], ...loose, ...accounts.map(a => [a.id, accountName(a)])]} {...rest} />;
}

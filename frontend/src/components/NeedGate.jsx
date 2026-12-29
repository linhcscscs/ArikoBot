/* Parts a page needs but the install left out. NeedGate wraps a page whose leaf declares `needs` (modules/<parent>/index.js):
   a missing required part takes the page's place until the user downloads it. NeedNote sits beside the one option that
   uses an optional part. Nothing downloads before the button; a gated page mounts once it can run. */
import { tx, fromServer } from '../i18n/core.js';
import { useId } from 'react';
import { missing, useModules } from '../lib/needs.js';
import { NeedOffer } from '../modules/system/settings/NeedModule.jsx';
import './NeedGate.css';

export default function NeedGate({ needs, children }) {
  // only a required part blocks; a page without one never asks the server
  return needs?.some(s => !s.endsWith('?')) ? <Gate needs={needs}>{children}</Gate> : children;
}

function Gate({ needs, children }) {
  const modules = useModules(), title = useId();
  const lack = missing(needs, modules).filter(n => !n.optional);
  // not the page for a moment, then the gate: nothing typed into it gets lost
  if (modules === undefined) return <p className="hint" role="status">{tx('HM_LOADING')}</p>;
  if (!lack.length) return children;
  return <div className="need-gate" role="region" aria-labelledby={title}>
    <p className="need-eyebrow">{tx('NEED_PAGE_LABEL')}</p>
    <h3 id={title}>{tx('NEED_PAGE_TITLE')}</h3>
    <p className="hint">{tx('NEED_PAGE_ABOUT')}</p>
    {lack.map(({ module: m }) => <div className="need-part" key={m.id}>
      <b>{fromServer(m.nameCode, null, m.name)}</b>
      <NeedOffer module={m} />
    </div>)}
  </div>;
}

export function NeedNote({ id }) {
  const lack = missing([id + '?'], useModules())[0];
  if (!lack) return null;
  return <div className="need-note">
    <b>{tx('NEED_OPTION', fromServer(lack.module.nameCode, null, lack.module.name))}</b>
    <NeedOffer module={lack.module} />
  </div>;
}

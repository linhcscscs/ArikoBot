/* A feature that needs a download: choosing it opens this, and the choice is only made once the download is there. */
import { tx, fromServer, named } from '../../../i18n/core.js';
import { useEffect, useState } from 'react';
import { api } from '../../../lib/api.js';
import { useDialog } from '../../../lib/dialog.js';
import { Check } from '../../../components/ui.jsx';
import { useJob, JobStatus } from '../../../components/job.jsx';
import { onNeed, changed } from '../../../lib/needs.js';

/* what the part is (its size is in the server's text), its licence, and Download with progress / error; nothing starts
   before the button. Also used by the page gate and the option notes (components/NeedGate.jsx). */
export function NeedOffer({ module: m, done, extra }) {
  const [agreed, setAgreed] = useState(false);
  const job = useJob();
  const download = async () => {
    if (await job.run(() => api('/api/modules', { body: { id: m.id, agree: agreed } }))) { changed(); done?.(); }
  };
  const about = fromServer(m.aboutCode, null, m.about), license = fromServer(m.licenseCode, null, m.license), name = fromServer(m.nameCode, null, m.name);
  return <>
    <p className="hint">{tx('NOT_MACHINE_SO_MUST_DOWNLOADED_USE', about)}</p>
    {license && <><p className="hint">{license}</p><Check small checked={agreed} onChange={setAgreed} aria-label={named(tx('I_AGREE_TO_THE_LICENSE'), name)}>{tx('I_AGREE_TO_THE_LICENSE')}</Check></>}
    <JobStatus state={job.state} motion="download">{() => null}</JobStatus>
    <div className="pathrow" style={{ marginTop: 12 }}>
      <button type="button" className="btn pri" data-need={m.id} aria-label={tx('DOWNLOAD') + ' ' + name} disabled={job.busy || (!!m.license && !agreed)} onClick={download}>{tx('DOWNLOAD')}</button>
      {extra?.(job.busy)}
    </div>
  </>;
}

export default function NeedModule() {
  const [ask, setAsk] = useState(null); // {module, then, n}
  useEffect(() => onNeed(next => setAsk({ ...next, n: Date.now() })), []);
  const box = useDialog(!!ask, () => setAsk(null));
  if (!ask) return null;
  const { module: m, then } = ask;
  const name = fromServer(m.nameCode, null, m.name);
  return <div className="dlg" ref={box} role="dialog" aria-modal="true" aria-labelledby="need-title" id="need-dialog"><div className="card">
    <h3 id="need-title">{tx('NEEDS_TO_BE_DOWNLOADED', name)}</h3>
    {/* a new ask starts with the licence unticked and no old progress; another dialog may be open by the end */}
    <NeedOffer key={ask.n} module={m} done={() => { then(); setAsk(now => now === ask ? null : now); }}
      extra={busy => <button type="button" className="pick" id="need-cancel" onClick={() => setAsk(null)}>{busy ? tx('HIDE') : tx('DO_NOT_USE_THIS_FEATURE')}</button>} />
  </div></div>;
}

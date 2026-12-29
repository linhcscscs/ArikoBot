/* The installer puts in the basic app only: on first start, ask which optional parts to download. Asked again if an update dropped one of them. */
import { tx, fromServer, named, listed } from '../../../i18n/core.js';
import { useEffect, useState } from 'react';
import { useApp } from '../../../context.jsx';
import { api } from '../../../lib/api.js';
import { useDialog } from '../../../lib/dialog.js';
import { changed } from '../../../lib/needs.js';
import { Check } from '../../../components/ui.jsx';
import { useJob, JobStatus } from '../../../components/job.jsx';
import Mascot from '../../../components/Mascot.jsx';

export default function FirstRun() {
  const { setup } = useApp();
  const [list, setList] = useState(null); // null = nothing to ask
  const [picked, setPicked] = useState({});
  const [agreed, setAgreed] = useState(false);
  const [done, setDone] = useState(null); // null: not finished; then the names of the parts that failed
  const [again, setAgain] = useState(false); // asked again: parts the user had downloaded are gone (an update replaced python-rt)
  const job = useJob();
  const forget = () => api('/api/modules/chosen', { body: { id: '' } }).catch(() => {});

  useEffect(() => {
    if (!setup.ready) return;
    (async () => {
      const { chosen } = await api('/api/modules/chosen');
      if (chosen && !chosen.length) return; // answered, nothing was wanted
      const missing = (await api('/api/modules')).filter(m => !m.installed);
      if (chosen && !missing.some(m => chosen.includes(m.id))) return;
      if (!missing.length) return void forget();
      setPicked(Object.fromEntries((chosen || []).map(id => [id, true])));
      setAgain(!!chosen);
      setList(missing);
    })().catch(() => {}); // a server without this API (plain Python) asks nothing
  }, [setup.ready]);
  const skip = () => { forget(); setList(null); };
  const dismiss = job.state ? () => setList(null) : skip; // Escape and the button do the same: hiding while downloading, else answering "basic only"
  const box = useDialog(!!list, dismiss);
  if (!list) return null;

  const wanted = list.filter(m => picked[m.id]);
  const needsAgreement = wanted.some(m => m.license) && !agreed;
  const download = async () => {
    await forget();
    const failed = []; // the next part's progress replaces an error on screen: keep them for the end
    for (const m of wanted) {
      // a part an earlier one required (torch, ocr) came with it
      if ((await api('/api/modules').catch(() => [])).some(x => x.id === m.id && x.installed)) continue;
      if (!await job.run(() => api('/api/modules', { body: { id: m.id, agree: agreed } }))) failed.push(fromServer(m.nameCode, null, m.name));
    }
    changed(); // the page gates and option notes ask again
    setDone(failed);
  };

  return <div className="dlg" ref={box} role="dialog" aria-modal="true" aria-labelledby="first-title" id="first-run"><div className="card">
    {!job.state && <Mascot className="aside" motion="wave" size={52} />}
    <h3 id="first-title">{tx('WHICH_EXTRA_FEATURES_TO_DOWNLOAD')}</h3>
    <p className="hint">{again ? tx('PARTS_GONE_AFTER_UPDATE') : tx('BASIC_TRANSLATION_READY_PARTS_BELOW_DOWNLOADED')}</p>
    {!job.state && list.map(m => { const name = fromServer(m.nameCode, null, m.name), about = fromServer(m.aboutCode, null, m.about), license = fromServer(m.licenseCode, null, m.license); return <div key={m.id} data-optional={m.id} style={{ marginBottom: 10 }}>
      <Check checked={!!picked[m.id]} onChange={on => setPicked({ ...picked, [m.id]: on })}>{name}</Check>
      <p className="hint">{about}{license && <span> {license}</span>}</p>
      {m.license && picked[m.id] && <Check small checked={agreed} onChange={setAgreed} aria-label={named(tx('I_AGREE_TO_THE_LICENSE'), name)}>{tx('I_AGREE_TO_THE_LICENSE')}</Check>}
    </div>; })}
    <JobStatus state={job.state} motion="download">{() => done?.length ? null : <div className="res ok">{done ? tx('INSTALLED') : tx('INSTALLING_THE_NEXT_PART')}</div>}</JobStatus>
    {done?.length > 0 && <div className="res err" role="alert">{tx('PARTS_NOT_INSTALLED_RETRY_IN_SETTINGS', listed(done))}</div>}
    <div className="pathrow" style={{ marginTop: 12 }}>
      {!job.state && <button type="button" className="btn pri" disabled={!wanted.length || needsAgreement} onClick={download}>{tx('DOWNLOAD_SELECTED')}</button>}
      <button type="button" className="pick" id="first-skip" onClick={dismiss}>{!job.state ? tx('BASIC_VERSION_ONLY') : done ? tx('CLOSE') : tx('HIDE_KEEPS_DOWNLOADING_IN_BACKGROUND')}</button>
    </div>
  </div></div>;
}

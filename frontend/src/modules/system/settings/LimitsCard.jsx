/* How much of the machine the jobs may take. */
import { tx } from '../../../i18n/core.js';
import { useEffect, useState } from 'react';
import { api } from '../../../lib/api.js';
import { Card, Check, Select } from '../../../components/ui.jsx';

const range = n => Array.from({ length: n }, (_, i) => String(i + 1));

export default function LimitsCard({ active }) {
  const [d, setD] = useState(null);
  const [error, setError] = useState('');
  const call = options => api('/api/limits', options).then(x => { setD(x); setError(''); }).catch(e => setError(e.message));
  useEffect(() => { if (active) call(); }, [active]); // eslint-disable-line react-hooks/exhaustive-deps
  /* shown at once, so a second change made before the answer is built on the first */
  const save = change => { const limits = { ...d.limits, ...change }; setD({ ...d, limits }); call({ method: 'PUT', body: limits }); };

  return <Card title={tx('RESOURCE_LIMITS')} id="limits">
    {error && <p className="err" role="alert">{error}</p>}
    {d && <>
      <p className="hint">{tx('THIS_MACHINE_HAS_CPU_THREADS', d.cores, d.nvidia && ' · card NVIDIA', d.amd && ' · card AMD')}</p>
      <div className="grid">
        <div><label className="f" htmlFor="lim-threads">{tx('CPU_THREADS_ALLOWED')}</label>
          <Select id="lim-threads" value={String(d.limits.threads)} onChange={v => save({ threads: +v })} options={[['0', tx('ALL')], ...range(d.cores).map(x => [x, x])]} /></div>
        <div><label className="f" htmlFor="lim-jobs">{tx('CONCURRENT_JOBS')}</label>
          <Select id="lim-jobs" value={String(d.limits.maxJobs)} onChange={v => save({ maxJobs: +v })} options={range(8).map(x => [x, x])} /></div>
      </div>
      <div className="checks" style={{ marginTop: 10 }}>
        <Check checked={d.limits.lowPriority} onChange={v => save({ lowPriority: v })}>{tx('LOW_PRIORITY_LESS_LAG_WHILE_DOING')}</Check>
        <Check checked={d.limits.gpu} onChange={v => save({ gpu: v })}>{tx('USE_THE_GPU')}</Check>
      </div>
      {d.amd && <p className="hint">{tx('AMD_GPU_VIDEO_EXPORT_ACCELERATED_AMF')}</p>}
      <p className="hint">{tx('APPLIES_JOBS_STARTED_AFTER_CHANGE_RAM')}</p>
    </>}
  </Card>;
}

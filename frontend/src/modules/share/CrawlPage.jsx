/* Data collection: list of pages in, table + CSV/JSON out. */
import { tx, fromServer } from '../../i18n/core.js';
import { useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api } from '../../lib/api.js';
import { skillText } from '../../lib/skills.js';
import { Card, Text, Area, Check, SkillSelect } from '../../components/ui.jsx';
import { useJob, JobStatus, fileUrl } from '../../components/job.jsx';

export default function CrawlPage() {
  const { s, skills, patchDraft, go } = useApp();
  const [v, setV] = useState({ urls: '', follow: false, max: '20', ai: false, skill: undefined, ask: '' });
  const [result, setResult] = useState(null); // {id, files, rows}
  const job = useJob();
  const set = k => value => setV(o => ({ ...o, [k]: value }));

  const run = async () => {
    let ai = null;
    if (v.ai) {
      if (!s.refine) return job.fail(tx('CHOOSE_AI_PROVIDER_GENERAL_SETTINGS_TAB'));
      const instruction = [skillText(skills, v.skill ?? skills.def.crawl), v.ask.trim()].filter(Boolean).join('\n\n');
      if (!instruction) return job.fail(tx('CHOOSE_SKILL_ENTER_REQUEST_AI'));
      if (instruction.length > 10000) return job.fail(tx('SKILL_PLUS_REQUEST_EXCEEDS_10000_CHARACTERS'));
      ai = { provider: s.refine, model: s.rmodel, url: s.rurl, key: s.rkey, instruction };
    }
    setResult(null);
    const urls = v.urls.split('\n').map(x => x.trim()).filter(Boolean);
    const done = await job.run(() => api('/api/crawl', { body: { urls, follow: v.follow, maxPages: +v.max || 20, ai } }));
    if (done) try { setResult({ id: done.id, files: done.files, rows: await api(fileUrl(done.id, done.files.json)) }); } catch (e) { job.fail(e.message); }
  };
  /* a collected page becomes the draft of a new post; its address goes to the affiliate tool */
  const toPost = x => {
    patchDraft({ title: x.title.replace(/[<>]/g, '').slice(0, 100), description: [x.ai || x.description, x.price && (tx('PRICE') + ' ') + x.price].filter(Boolean).join('\n').slice(0, 5000), url: x.url });
    go('post');
  };

  return <>
    <Card title={tx('COLLECT_DATA_FROM_WEB_PAGES')}>
      <label className="f" htmlFor="cr-urls">{tx('LINKS_READ_ONE_PER_LINE')}</label><Area id="cr-urls" rows="5" value={v.urls} onChange={set('urls')} placeholder="https://…" />
      <div className="checks" style={{ marginTop: 10 }}><Check checked={v.follow} onChange={set('follow')}>{tx('ALSO_READ_LINKED_PAGES_SAME_WEBSITE')}</Check></div>
      <label className="f" htmlFor="cr-max">{tx('MAX_PAGES_1_100')}</label><Text id="cr-max" value={v.max} onChange={set('max')} inputMode="numeric" />
      <div className="checks" style={{ marginTop: 12 }}><Check checked={v.ai} onChange={set('ai')}>{tx('USE_THIRD_PARTY_AI_PROCESS_RESULT')}</Check></div>
      {v.ai && <div>
        <label className="f" htmlFor="cr-skill">{tx('SKILLS')}</label><SkillSelect id="cr-skill" role="crawl" value={v.skill} onChange={set('skill')} />
        <label className="f" htmlFor="cr-ask">{tx('AI_REQUEST_APPLIED_EACH_PAGE')}</label><Area id="cr-ask" rows="3" maxLength="2000" value={v.ask} onChange={set('ask')} placeholder={tx('WRITE_3_SENTENCE_SALES_CAPTION_VIETNAMESE')} />
        <p className="hint">{tx('USES_PROVIDER_MODEL_KEY_FROM_GENERAL')}</p>
      </div>}
      <button type="button" className="go" id="cr-go" style={{ marginTop: 12 }} disabled={job.busy} onClick={run}>{tx('COLLECT')}</button>
      <JobStatus state={job.state}>{() => result && <div className="res ok">{tx('FINISHED_READING_PAGES', result.rows.length, <div className="files">
        <a href={fileUrl(result.id, result.files.csv)} download>{tx('CSV_TABLE_OPENS_IN_EXCEL')}</a><a href={fileUrl(result.id, result.files.json)} download>.json</a></div>)}</div>}</JobStatus>
      <p className="hint">{tx('GETS_PAGES_TITLE_DESCRIPTION_PRICE_IMAGES')}</p>
    </Card>
    <Card title={tx('RESULT')}>
      <div id="cr-out">{result ? <table className="lt"><tbody><tr><th>{tx('TITLE')}</th><th>{tx('PRICE_2')}</th><th>{tx('DESCRIPTION_AI')}</th><th /></tr>
        {result.rows.map((x, i) => { const err = fromServer(x.errorCode, x.errorArgs, x.error); return <tr key={i}><td><a translate="no" href={x.url} target="_blank" rel="noopener noreferrer" style={{ color: 'var(--accent)' }}>{x.title || x.url}</a></td><td>{x.price}</td>
          <td translate={err ? undefined : 'no'}>{err ? <span className="warn">{err}</span> : (x.ai || x.description).slice(0, 200)}</td>
          <td className="act">{x.title && <button type="button" className="pick" data-use={i} onClick={() => toPost(x)}>{tx('NEW_POST')}</button>}</td></tr>; })}
      </tbody></table> : <p className="hint">{tx('NONE_YET_2')}</p>}</div>
    </Card>
  </>;
}

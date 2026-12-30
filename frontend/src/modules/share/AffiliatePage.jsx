import { tx } from '../../i18n/core.js';
import { useCallback, useEffect, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api } from '../../lib/api.js';
import { Card, Field, Select, Text, Msg } from '../../components/ui.jsx';
import { PLATFORMS, affiliateLink, withLink } from './social.js';
import { fillDownload } from './DownloadPage.jsx';

export default function AffiliatePage({ active }) {
  const { draft, patchDraft, go } = useApp();
  const [templates, setTemplates] = useState([]);
  const [v, setV] = useState({ pick: '', sub: '', out: '', disclosure: '', name: '', template: '', note: tx('AFFILIATE_DISCLOSURE_DEFAULT'), shopeeId: '', defTo: '' });
  const [msg, setMsg] = useState(null);
  const set = k => value => setV(o => ({ ...o, [k]: value }));
  const fail = e => setMsg({ text: e.message });
  const [setup, setSetup] = useState(null); // no template at the first load: the templates card comes first, and stays there
  const load = useCallback(() => api('/api/social/affiliate').then(list => { setTemplates(list); setSetup(o => o ?? !list.length); }).catch(fail), []);
  useEffect(() => { if (active) load(); }, [active, load]);
  const pick = templates.some(t => t.name === v.pick) ? v.pick : templates[0]?.name || '';

  const save = async (name, template, done) => {
    try { await api('/api/social/affiliate', { body: { name, template, disclosure: v.note } }); await load(); set('pick')(name); setMsg({ ok: true, text: done }); }
    catch (e) { fail(e); }
  };
  const shopee = () => {
    const id = v.shopeeId.trim();
    if (!/^\d{5,20}$/.test(id)) return setMsg({ text: tx('SHOPEE_AFFILIATE_ID_STRING_DIGITS_PART') });
    save('Shopee', `https://s.shopee.vn/an_redir?origin_link={url_enc}&affiliate_id=${id}&sub_id={sub}`,
      tx('SHOPEE_TEMPLATE_ADDED_CREATE_TEST_LINK'));
  };
  const make = async () => {
    try { const r = await affiliateLink(pick, draft.url, v.sub); setV(o => ({ ...o, out: r.link, disclosure: r.disclosure })); setMsg(null); }
    catch (e) { fail(e); }
  };
  const use = () => {
    if (!v.out) return setMsg({ text: tx('CREATE_THE_LINK_FIRST') });
    patchDraft(d => ({ comment: withLink(d.comment, { link: v.out, disclosure: v.disclosure }) }));
    go('post');
  };
  /* all platforms: the common text, and no platform keeps its own */
  const saveDefault = async () => {
    if (!v.out) return setMsg({ text: tx('CREATE_THE_LINK_FIRST') });
    try {
      const d = await api('/api/social/comment-defaults'), text = withLink('', { link: v.out, disclosure: v.disclosure });
      await api('/api/social/comment-defaults', { body: v.defTo ? { comment: d.comment, platforms: { ...d.platforms, [v.defTo]: text } } : { comment: text, platforms: {} } }); window.dispatchEvent(new Event('vt-comment-default'));
      setMsg({ ok: true, text: tx('DEFAULT_COMMENT_SAVED') });
    } catch (e) { fail(e); }
  };
  const remove = async name => { if (confirm((tx('DELETE_TEMPLATE') + ' ') + name + '?')) { await api('/api/social/affiliate/' + encodeURIComponent(name), { method: 'DELETE' }).catch(fail); load(); } };

  const linkCard = <Card title={tx('CREATE_AFFILIATE_LINK')}>
      <div className="grid">
        <Field label={tx('TEMPLATE')}><Select id="af-pick" value={pick} onChange={set('pick')} options={templates.length ? templates.map(t => [t.name, t.name]) : [['', tx('NO_SAMPLE_YET')]]} /></Field>
        <Field label={tx('EXTRA_TRACKING_CODE_OPTIONAL_REPLACES_SUB')}><Text value={v.sub} onChange={set('sub')} placeholder="video-12" /></Field>
      </div>
      <label className="f" htmlFor="af-url">{tx('PRODUCT_LINK')}</label><Text type="url" id="af-url" value={draft.url} onChange={url => patchDraft({ url })} placeholder="https://…" />
      <button type="button" className="go" id="af-make" style={{ marginTop: 12 }} onClick={make}>{tx('CREATE_LINK')}</button>{' '}
      <button type="button" className="pick" id="af-find-video" disabled={!draft.url?.trim()} onClick={() => { fillDownload(draft.url.trim()); go('download'); }}>{tx('FIND_PRODUCT_VIDEO')}</button>
      <label className="f" htmlFor="af-out">{tx('RESULT')}</label><input type="text" id="af-out" readOnly value={v.out} />
      <button type="button" className="pick" id="af-use" disabled={!v.out} style={{ marginTop: 10 }} onClick={use}>{tx('ATTACH_COMMENT_NEW_POST')}</button>
      <div className="pathrow" style={{ marginTop: 10 }}>
        <Select id="af-def-to" aria-label={tx('DEFAULT_COMMENT_FOR')} value={v.defTo} onChange={set('defTo')} options={[['', tx('ALL_PLATFORMS')], ...Object.entries(PLATFORMS)]} />
        <button type="button" className="pick" id="af-default" disabled={!v.out} onClick={saveDefault}>{tx('SAVE_AS_DEFAULT_COMMENT')}</button>
      </div><Msg msg={msg} />
    </Card>;
  const templateCard = <Card title={tx('YOUR_TEMPLATES')}>
      <label className="f" htmlFor="af-shopee-id">{tx('SHOPEE_ENTER_AFFILIATE_ID_CREATE_READY')}</label>
      <div className="pathrow"><Text id="af-shopee-id" value={v.shopeeId} onChange={set('shopeeId')} inputMode="numeric" placeholder="17300000000" />
        <button type="button" className="pick" id="af-shopee" onClick={shopee}>{tx('ADD_SHOPEE_TEMPLATE')}</button></div>
      <p className="hint">{tx('GET_CODE_FROM_AFFILIATE_PROGRAM_JOINED', <b>{tx('ADD_PARAMETERS')}</b>, <code>{tx('EXAMPLE_AFFILIATE_PARAMS')}</code>, <b>{tx('WRAPPER_LINK')}</b>, <code>{tx('EXAMPLE_AFFILIATE_WRAPPER')}</code>)}</p>
      <div className="grid">
        <Field label={tx('TEMPLATE_NAME')}><Text value={v.name} onChange={set('name')} placeholder={tx('MARKETPLACE_A')} /></Field>
        <Field label={tx('TEMPLATE')}><Text value={v.template} onChange={set('template')} placeholder="tag=abc-20" /></Field>
      </div>
      <label className="f" htmlFor="af-note">{tx('PUBLIC_CAPTION_SHOWN_LINK')}</label><Text id="af-note" value={v.note} onChange={set('note')} />
      <p className="hint">{tx('ADVERTISING_LAWS_PLATFORM_TERMS_USUALLY_REQUIRE')}</p>
      <button type="button" className="pick" onClick={() => save(v.name, v.template, tx('TEMPLATE_SAVED'))}>{tx('SAVE_TEMPLATE')}</button>
      {templates.map(t => <div className="voice-item" key={t.name}><div><b translate="no">{t.name}</b> <span className="hint">{t.template}</span></div>
        <button type="button" className="pick" onClick={() => remove(t.name)}>{tx('DELETE')}</button></div>)}
    </Card>;
  return setup ? <>{templateCard}{linkCard}</> : <>{linkCard}{templateCard}</>;
}

/* An affiliate link built from a saved template, handed to the comment box next to it. Shows nothing until a template exists. */
import { tx } from '../../i18n/core.js';
import { useEffect, useState } from 'react';
import { api } from '../../lib/api.js';
import { Field, Select, Text, Msg } from '../../components/ui.jsx';
import { affiliateLink } from './social.js';

/* platform / postId (when the post is known) are kept with the link made from a book product, so a report can be matched to the post */
export default function LinkInsert({ id, product = '', active = true, onLink, platform = '', postId = '', postLink = '' }) {
  const [templates, setTemplates] = useState([]);
  const [v, setV] = useState({ pick: '', product: null, sub: '', book: '' });
  const [book, setBook] = useState([]);
  const [msg, setMsg] = useState(null);
  const set = k => value => setV(o => ({ ...o, [k]: value }));
  useEffect(() => { if (active) { api('/api/social/affiliate').then(setTemplates).catch(() => {}); api('/api/products').then(setBook).catch(() => {}); } }, [active]);
  const chosen = book.find(p => p.id === v.book);
  const choose = b => setV(o => ({ ...o, book: b, product: book.find(p => p.id === b)?.url ?? null }));
  const pick = templates.some(t => t.name === v.pick) ? v.pick : templates[0]?.name || '';
  const insert = async () => {
    try {
      onLink(chosen ? await api('/api/products/link', { body: { productId: chosen.id, template: pick, url: v.product ?? product, platform, postId, postLink, sub: v.sub } })
        : await affiliateLink(pick, v.product ?? product, v.sub)); setMsg(null);
    }
    catch (e) { setMsg({ text: e.message }); }
  };
  if (!templates.length) return null;
  return <details style={{ marginTop: 10 }}><summary>{tx('INSERT_AFFILIATE_LINK')}</summary>
    <div className="grid">
      <Field label={tx('TEMPLATE')}><Select id={id + '-template'} value={pick} onChange={set('pick')} options={templates.map(t => [t.name, t.name])} /></Field>
      <Field label={tx('EXTRA_TRACKING_CODE_OPTIONAL_REPLACES_SUB')}><Text id={id + '-sub'} value={v.sub} onChange={set('sub')} placeholder={chosen ? tx('PRODUCTS_SUB_AUTO') : 'video-12'} /></Field>
    </div>
    {book.length > 0 && <Field label={tx('PRODUCTS_PICK')}><Select id={id + '-book'} value={v.book} onChange={choose} options={[['', tx('PRODUCTS_PICK_NONE')], ...book.map(p => [p.id, p.name])]} /></Field>}
    <Field label={tx('PRODUCT_LINK')}><Text id={id + '-product'} type="url" value={v.product ?? product} onChange={set('product')} placeholder="https://…" /></Field>
    <button type="button" className="pick" id={id + '-insert'} style={{ marginTop: 8 }} onClick={insert}>{tx('INSERT_LINK')}</button><Msg msg={msg} />
  </details>;
}

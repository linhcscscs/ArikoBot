/* Sổ sản phẩm: the products, the tracking links made for them, and the affiliate network's report matched to those links by sub id. */
import { tx } from '../../i18n/core.js';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api } from '../../lib/api.js';
import { Card, Field, Select, Text, Area, Check, PathInput, Empty, Msg, Wide } from '../../components/ui.jsx';
import { PLATFORMS } from './social.js';
import ExcelBar from '../../components/ExcelBar.jsx';

const BLANK = { id: '', name: '', url: '', shop: '', price: '', commission: '', note: '', tags: '' };
const FIELDS = [['sub', 'PRODUCTS_MAP_SUB'], ['clicks', 'PRODUCTS_MAP_CLICKS'], ['orders', 'PRODUCTS_MAP_ORDERS'], ['commission', 'PRODUCTS_MAP_COMMISSION'], ['date', 'PRODUCTS_MAP_DATE'], ['product', 'PRODUCTS_MAP_PRODUCT'], ['order', 'PRODUCTS_MAP_ORDER_ID']];
const n = { format: v => new Intl.NumberFormat(document.documentElement.lang || 'vi').format(v) }; // the page's language, read when drawn (not when this file loads)
const pct = v => v == null ? '–' : (v * 100).toFixed(1) + '%';
const day = s => (s || '').slice(0, 10);
// commission is one number only when every row had one currency; amounts in different currencies are listed, never added ('' = unknown)
const money = s => s.commission != null ? n.format(s.commission) + (s.currency == null ? '' : ' ' + (s.currency || '—'))
  : Object.entries(s.commissions).map(([c, v]) => n.format(v) + ' ' + (c || '—')).join(' · ');

export default function ProductsPage({ active }) {
  const [list, setList] = useState([]);
  const [links, setLinks] = useState([]);
  const [f, setF] = useState(BLANK);
  const [q, setQ] = useState('');
  const [msg, setMsg] = useState(null);
  const [busy, setBusy] = useState(false); // a double click must not save the product twice
  const fail = e => setMsg({ text: e.message });
  const set = k => value => setF(o => ({ ...o, [k]: value }));
  const load = useCallback(() => Promise.all([api('/api/products'), api('/api/products/links')]).then(([p, l]) => { setList(p); setLinks(l); }).catch(fail), []);
  useEffect(() => { if (active) load(); }, [active, load]);

  const save = async () => {
    setBusy(true);
    try {
      await api('/api/products', { body: { id: f.id, name: f.name, url: f.url, shop: f.shop, price: f.price === '' ? null : Number(f.price), commission: f.commission === '' ? null : Number(f.commission), note: f.note, tags: f.tags.split(','), seen: f.seen } });
      setF(BLANK); setMsg({ ok: true, text: tx('PRODUCTS_SAVED') }); load();
    } catch (e) { fail(e); if (e.status === 409 || e.status === 404) load(); } finally { setBusy(false); } // changed or deleted in another window: said, the typed form kept, the list read again for the next Edit
  };
  const edit = p => { setF({ id: p.id, seen: p.seen, name: p.name, url: p.url, shop: p.shop, price: p.price ?? '', commission: p.commission ?? '', note: p.note, tags: p.tags.join(', ') }); setMsg(null); };
  const remove = async p => { if (confirm(tx('PRODUCTS_DELETE_CONFIRM', p.name))) { await api('/api/products/' + p.id, { method: 'DELETE' }).catch(fail); if (p.id === f.id) setF(BLANK); load(); } };
  const shown = list.filter(p => !q.trim() || [p.name, p.shop, p.note, ...p.tags].join(' ').toLowerCase().includes(q.trim().toLowerCase()));

  const setPost = (l, post) => api('/api/products/links/' + l.id, { method: 'PUT', body: { postLink: post, postId: l.postId } }).then(load); // LinksCard shows a refusal by the box
  const removeLink = async l => { if (confirm(tx('PRODUCTS_LINK_DELETE_CONFIRM', l.sub))) { await api('/api/products/links/' + l.id, { method: 'DELETE' }).catch(fail); load(); } };

  return <>
    <Card title={tx('PRODUCTS_BOOK')}>
      <div className="grid">
        <Field label={tx('PRODUCTS_NAME')}><Text id="pr-name" value={f.name} onChange={set('name')} /></Field>
        <Field label={tx('PRODUCT_LINK')}><Text id="pr-url" type="url" value={f.url} onChange={set('url')} placeholder="https://…" /></Field>
        <Field label={tx('PRODUCTS_SHOP')}><Text id="pr-shop" value={f.shop} onChange={set('shop')} /></Field>
        <Field label={tx('PRODUCTS_TAGS')}><Text id="pr-tags" value={f.tags} onChange={set('tags')} /></Field>
        <Field label={tx('PRODUCTS_PRICE')}><Text id="pr-price" type="number" min="0" value={f.price} onChange={set('price')} /></Field>
        <Field label={tx('PRODUCTS_COMMISSION_PERCENT')}><Text id="pr-commission" type="number" min="0" max="100" step="0.1" value={f.commission} onChange={set('commission')} /></Field>
      </div>
      <Field label={tx('PRODUCTS_NOTE')}><Area id="pr-note" rows={2} value={f.note} onChange={set('note')} /></Field>
      <div className="pathrow" style={{ marginTop: 10 }}>
        <button type="button" className="go" id="pr-save" disabled={busy} onClick={save}>{tx('PRODUCTS_SAVE')}</button>
        {f.id && <button type="button" className="pick" onClick={() => setF(BLANK)}>{tx('PRODUCTS_NEW')}</button>}
      </div><Msg msg={msg} />
      <ExcelBar list="products" onDone={load} />
      {list.length > 0 && <Field label={tx('PRODUCTS_SEARCH')}><Text id="pr-search" value={q} onChange={setQ} /></Field>}
      {!list.length && <Empty>{tx('PRODUCTS_EMPTY')}</Empty>}
      {shown.map(p => <div className="voice-item" key={p.id}>
        <div><b translate="no">{p.name}</b> <span className="hint">{[p.shop, p.price != null && n.format(p.price), p.commission != null && p.commission + '%', ...p.tags.map(t => '#' + t)].filter(Boolean).join(' · ')}</span>
          {p.url && <div className="hint">{p.url}</div>}</div>
        <div><button type="button" className="pick" aria-label={tx('PRODUCTS_EDIT') + ' ' + p.name} onClick={() => edit(p)}>{tx('PRODUCTS_EDIT')}</button> <button type="button" className="pick" aria-label={tx('DELETE') + ' ' + p.name} onClick={() => remove(p)}>{tx('DELETE')}</button></div>
      </div>)}
    </Card>
    <LinksCard links={links} setPost={setPost} remove={removeLink} />
    <ImportCard onDone={load} />
    <ResultCard active={active} links={links} />
  </>;
}

function LinksCard({ links, setPost, remove }) {
  const [edit, setEdit] = useState({});
  const [msg, setMsg] = useState(null); // a refused post link: said here, and the typed text stays
  return <Card title={tx('PRODUCTS_LINKS_MADE')}>
    {!links.length ? <p className="hint">{tx('PRODUCTS_LINKS_EMPTY')}</p>
      : <Wide label={tx('PRODUCTS_LINKS_MADE')}><table className="lt" id="pr-links"><thead><tr><th>{tx('PRODUCTS_COL_PRODUCT')}</th><th>{tx('PRODUCTS_COL_SUB')}</th><th>{tx('PRODUCTS_COL_PLATFORM')}</th><th>{tx('PRODUCTS_COL_POST')}</th><th>{tx('PRODUCTS_COL_DATE')}</th><th aria-label={tx('ACTIONS')}></th></tr></thead>
        <tbody>{[...links].reverse().map(l => <tr key={l.id}><td translate="no">{l.productName}</td><td><code>{l.sub}</code></td><td>{PLATFORMS[l.platform] || l.platform}</td>
          <td><Text aria-label={tx('PRODUCTS_COL_POST')} value={edit[l.id] ?? (l.postLink || l.postId)} onChange={v => setEdit(o => ({ ...o, [l.id]: v }))} />{edit[l.id] != null && edit[l.id] !== (l.postLink || l.postId) &&
            <button type="button" className="pick" onClick={() => { setMsg(null); setPost(l, edit[l.id]).then(() => setEdit(o => ({ ...o, [l.id]: undefined })), e => setMsg({ text: e.message })); }}>{tx('PRODUCTS_SAVE_POST')}</button>}</td>
          <td>{day(l.at)}</td><td><button type="button" className="pick" aria-label={tx('DELETE') + ' ' + l.sub} onClick={() => remove(l)}>{tx('DELETE')}</button></td></tr>)}</tbody></table></Wide>}
    <Msg msg={msg} />
  </Card>;
}

function ImportCard({ onDone }) {
  const [v, setV] = useState({ path: '', network: '', currency: 'VND' });
  const [pre, setPre] = useState(null); // { headers, sample, rows, map, saved }
  const [map, setMap] = useState(null);
  const [msg, setMsg] = useState(null);
  const [busy, setBusy] = useState(false); // a double click must not import the report twice
  const set = k => value => setV(o => ({ ...o, [k]: value }));
  const read = async () => {
    try { const r = await api('/api/products/report/preview', { body: v }); setPre(r); setMap(r.map); setMsg(null); }
    catch (e) { setPre(null); setMsg({ text: e.message }); }
  };
  const run = async () => {
    setBusy(true);
    try {
      const r = await api('/api/products/report/import', { body: { ...v, map } });
      setMsg({ ok: true, text: [tx('PRODUCTS_IMPORTED', r.added, r.duplicates, r.skipped), r.replaced > 0 && tx('PRODUCTS_IMPORTED_REPLACED', r.replaced), r.dateOrderAssumed && tx('PRODUCTS_DATE_ORDER_ASSUMED')].filter(Boolean).join(' ') }); window.dispatchEvent(new Event('vt-products-report')); onDone();
    } catch (e) { setMsg({ text: e.message }); } finally { setBusy(false); }
  };
  const col = k => String(map[k]);
  return <Card title={tx('PRODUCTS_IMPORT')}>
    <p className="hint">{tx('PRODUCTS_IMPORT_HINT')}</p>
    <Field label={tx('PRODUCTS_NETWORK')}><Text id="pr-network" value={v.network} onChange={set('network')} placeholder="Shopee" /></Field>
    <Field label={tx('PRODUCTS_CURRENCY')}><Text id="pr-currency" maxLength="3" value={v.currency} onChange={set('currency')} placeholder="VND" /></Field>
    <Field label={tx('PRODUCTS_FILE')}><PathInput id="pr-file" value={v.path} onChange={x => { set('path')(x); setPre(null); }} placeholder="C:\Users\...\report.csv" /></Field>
    <button type="button" className="pick" id="pr-read" style={{ marginTop: 8 }} onClick={read}>{tx('PRODUCTS_READ_FILE')}</button>
    {pre && map && <>
      <p className="hint">{tx('PRODUCTS_PREVIEW_ROWS', pre.rows)}{pre.saved ? ' · ' + tx('PRODUCTS_MAP_REMEMBERED') : ''}</p>
      <Wide label={tx('PRODUCTS_PREVIEW_ROWS', pre.rows)}><table className="lt"><thead><tr>{pre.headers.map((h, i) => <th key={i} translate="no">{h}</th>)}</tr></thead>
        <tbody>{pre.sample.map((r, i) => <tr key={i}>{pre.headers.map((_, j) => <td key={j} translate="no">{r[j]}</td>)}</tr>)}</tbody></table></Wide>
      <div className="grid">{FIELDS.map(([k, label]) => <Field key={k} label={tx(label)}>
        <Select id={'pr-map-' + k} value={col(k)} onChange={x => setMap(o => ({ ...o, [k]: Number(x) }))}
          options={[['-1', tx('PRODUCTS_NO_COLUMN')], ...pre.headers.map((h, i) => [String(i), h || '#' + (i + 1)])]} /></Field>)}</div>
      <Check checked={map.rowOrder} onChange={x => setMap(o => ({ ...o, rowOrder: x }))}>{tx('PRODUCTS_ROW_IS_ORDER')}</Check>
      <button type="button" className="go" id="pr-import" style={{ marginTop: 10 }} disabled={busy} onClick={run}>{tx('PRODUCTS_IMPORT_BUTTON')}</button>
    </>}
    <Msg msg={msg} />
  </Card>;
}

const HEAD = { background: 'none', border: 0, padding: 0, color: 'inherit', font: 'inherit', cursor: 'pointer' };
const COLS = [['clicks', 'PRODUCTS_CLICKS'], ['orders', 'PRODUCTS_ORDERS'], ['commission', 'PRODUCTS_COMMISSION'], ['conversion', 'PRODUCTS_CONVERSION']];

function ResultCard({ active }) {
  const [range, setRange] = useState({ from: '', to: '' });
  const [by, setBy] = useState('products');
  const [sort, setSort] = useState({ key: 'commission', dir: -1 });
  const [data, setData] = useState(null);
  const [nets, setNets] = useState([]);
  const [open, setOpen] = useState(false);
  const [msg, setMsg] = useState(null);
  const asked = useRef(0); // a slow answer for dates changed since must not replace the one on screen
  const load = useCallback(() => {
    const qs = new URLSearchParams(Object.entries(range).filter(([, x]) => x)).toString(), n = ++asked.current;
    return Promise.all([api('/api/products/report' + (qs ? '?' + qs : '')), api('/api/products/report/networks')]).then(([d, ns]) => { if (n === asked.current) { setData(d); setNets(ns); } }).catch(e => { if (n === asked.current) setMsg({ text: e.message }); });
  }, [range]);
  useEffect(() => { if (active) load(); }, [active, load]);
  useEffect(() => { window.addEventListener('vt-products-report', load); return () => window.removeEventListener('vt-products-report', load); }, [load]);
  const rows = useMemo(() => {
    const get = r => sort.key === 'name' ? (r.name ?? r.product + r.sub) : r.sum[sort.key] ?? -1;
    return [...(data?.[by] ?? [])].sort((a, b) => (get(a) > get(b) ? 1 : get(a) < get(b) ? -1 : 0) * sort.dir);
  }, [data, by, sort]);
  const head = (key, label) => <th key={key} aria-sort={sort.key === key ? (sort.dir < 0 ? 'descending' : 'ascending') : undefined}><button type="button" style={HEAD} onClick={() => setSort(s => ({ key, dir: s.key === key ? -s.dir : -1 }))}>{label}{sort.key === key ? (sort.dir < 0 ? ' ▼' : ' ▲') : ''}</button></th>;
  const clear = async name => { if (confirm(tx('PRODUCTS_CLEAR_CONFIRM', name))) { await api('/api/products/report/' + encodeURIComponent(name), { method: 'DELETE' }).catch(e => setMsg({ text: e.message })); load(); } };
  const cells = s => <><td>{n.format(s.clicks)}</td><td>{n.format(s.orders)}</td><td>{money(s)}</td><td>{pct(s.conversion)}</td></>;
  const t = data?.totals;
  return <Card title={tx('PRODUCTS_RESULTS')}>
    <div className="grid">
      <Field label={tx('PRODUCTS_FROM')}><Text id="pr-from" type="date" value={range.from} onChange={x => setRange(o => ({ ...o, from: x }))} /></Field>
      <Field label={tx('PRODUCTS_TO')}><Text id="pr-to" type="date" value={range.to} onChange={x => setRange(o => ({ ...o, to: x }))} /></Field>
    </div>
    <div className="seg" style={{ margin: '10px 0' }}>
      <button type="button" className={by === 'products' ? 'on' : ''} aria-pressed={by === 'products'} onClick={() => setBy('products')}>{tx('PRODUCTS_BY_PRODUCT')}</button>
      <button type="button" className={by === 'posts' ? 'on' : ''} aria-pressed={by === 'posts'} onClick={() => setBy('posts')}>{tx('PRODUCTS_BY_POST')}</button>
    </div>
    {!rows.length ? <p className="hint">{tx('PRODUCTS_NO_DATA')}</p>
      : <Wide label={tx('PRODUCTS_RESULTS')}><table className="lt" id="pr-result"><thead><tr>{head('name', by === 'products' ? tx('PRODUCTS_COL_PRODUCT') : tx('PRODUCTS_COL_POST'))}{COLS.map(([k, c]) => head(k, tx(c)))}</tr></thead>
        <tbody>{rows.map(r => <tr key={r.id}><td translate="no">{by === 'products' ? r.name : <>{r.product} <code>{r.sub}</code> <span className="hint">{r.postLink || r.postId}</span></>}</td>{cells(r.sum)}</tr>)}</tbody>
        <tfoot>{t.currencies.map(c => <tr key={c.currency}><th>{tx('PRODUCTS_TOTAL')} · {c.currency || '—'}</th>{cells(c.matched)}</tr>)}</tfoot></table></Wide>}
    {t && data.unmatched.count > 0 && <p className="hint" id="pr-unmatched">{tx('PRODUCTS_UNMATCHED_COUNT', data.unmatched.count)} · {money(t.unmatched)}{' '}
      <button type="button" className="pick" onClick={() => setOpen(o => !o)}>{tx('PRODUCTS_SHOW_UNMATCHED')}</button></p>}
    {open && data.unmatched.rows.length > 0 && <Wide label={tx('PRODUCTS_SHOW_UNMATCHED')}><table className="lt"><thead><tr><th>{tx('PRODUCTS_NETWORK')}</th><th>{tx('PRODUCTS_COL_SUB')}</th><th>{tx('PRODUCTS_COL_DATE')}</th><th>{tx('PRODUCTS_COL_PRODUCT')}</th>{COLS.slice(0, 3).map(([k, c]) => <th key={k}>{tx(c)}</th>)}</tr></thead>
      <tbody>{data.unmatched.rows.map((r, i) => <tr key={i}><td>{r.network}</td><td><code>{r.sub}</code></td><td>{r.date}</td><td translate="no">{r.product}</td><td>{n.format(r.clicks)}</td><td>{n.format(r.orders)}</td><td>{n.format(r.commission)} {r.currency || '—'}</td></tr>)}</tbody></table></Wide>}
    {nets.map(name => <div className="voice-item" key={name}><div><b translate="no">{name}</b></div><button type="button" className="pick" onClick={() => clear(name)}>{tx('PRODUCTS_CLEAR_NETWORK')}</button></div>)}
    <Msg msg={msg} />
  </Card>;
}

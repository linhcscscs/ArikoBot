/* Sổ thu chi: income and expenses per channel. Amounts are decimal strings, totals per currency are summed with integers (lib/ledger.js). */
import { tx, listed, named } from '../../i18n/core.js';
import { useEffect, useMemo, useState } from 'react';
import { useAsyncList } from '../../hooks/useAsyncList.js';
import { api } from '../../lib/api.js';
import { Button, Card, DataTable, Empty, ErrorBanner, Field, Msg, Select, StatusBadge, Text, Toolbar, Wide } from '../../components/ui.jsx';
import { parseAmount, parseDate, totalsBy, month, filterEntries, show, toCsv, fromCsv, decodeCsv } from '../../lib/ledger.js';
import { dayKey } from '../../lib/calendar.js';
import ExcelBar from '../../components/ExcelBar.jsx';
import { useRows } from './useRows.jsx';

const today = () => dayKey(new Date()); // the local day: toISOString is UTC, yesterday before 07:00 in Vietnam
const blank = () => ({ id: '', date: today(), kind: 'in', amount: '', currency: 'VND', channel: '', category: '', note: '' });
const CATEGORIES = ['LEDGER_CAT_AFFILIATE', 'LEDGER_CAT_ADS', 'LEDGER_CAT_SPONSOR', 'LEDGER_CAT_TOOLS', 'LEDGER_CAT_PAID', 'LEDGER_CAT_OTHER'];

// what the user typed: a long unbroken name wraps instead of pushing the buttons off the page, and is never translated
// whiteSpace undoes the table's nowrap (.tbl td): overflow-wrap cannot break a line white-space forbids
const WRAP = { overflowWrap: 'anywhere', whiteSpace: 'normal', minWidth: 80 };
const EMPTY = []; // the same empty list every render, so the memos below do not start over
/* what the search box looks in: the row as drawn, and the amount as typed */
const rowText = e => [e.date, e.kind === 'in' ? tx('LEDGER_IN') : tx('LEDGER_OUT'), show(e.amount), e.amount, e.currency, e.channel, e.category, e.note].join(' ');

function Totals({ title, rows, first, empty }) {
  const cols = [
    { key: 'first', title: first },
    { key: 'cur', title: tx('LEDGER_CURRENCY_SHORT') },
    { key: 'in', title: tx('LEDGER_IN'), align: 'right' },
    { key: 'out', title: tx('LEDGER_OUT'), align: 'right' },
    { key: 'left', title: tx('LEDGER_LEFT'), align: 'right' },
  ];
  return <Card title={title}>
    <DataTable className="tbl lt" label={title} columns={cols} rows={rows} empty={<Empty>{tx('LEDGER_EMPTY')}</Empty>}
      renderRow={r => <tr key={r.key + r.currency}>
        <td style={WRAP} translate="no">{r.key || empty}</td>
        <td>{r.currency}</td>
        <td style={{ textAlign: 'right' }}>{show(r.thu)}</td>
        <td style={{ textAlign: 'right' }}>{show(r.chi)}</td>
        <td style={{ textAlign: 'right' }} className={r.left.startsWith('-') ? 'warn' : 'ok'}>{show(r.left)}</td>
      </tr>} />
  </Card>;
}

export default function LedgerPage({ active }) {
  const { items: entries, error: loadErr, reload: load } = useAsyncList('/api/ledger', { active });
  const list = entries || EMPTY;
  const [f, setF] = useState(blank);
  const [flt, setFlt] = useState({ from: '', to: '', channel: '', kind: '' });
  const [msg, setMsg] = useState(null);
  const [busy, setBusy] = useState(false); // a double click must not add the entry twice
  const fail = e => setMsg({ text: e.message });
  const set = k => value => setF(o => ({ ...o, [k]: value }));
  const setFilter = k => value => setFlt(o => ({ ...o, [k]: value }));

  const shown = useMemo(() => filterEntries(list, flt), [list, flt]);
  const newest = useMemo(() => [...shown].reverse(), [shown]), { rows, find, more } = useRows(newest, rowText, 'lg-find');
  const byMonth = useMemo(() => totalsBy(shown, month).reverse(), [shown]), byChannel = useMemo(() => totalsBy(shown, e => e.channel), [shown]);
  const channels = useMemo(() => [...new Set(list.map(e => e.channel).filter(Boolean))].sort(), [list]);

  const save = async () => {
    // an amount the edit form was filled with is the app's own "123.456" and stays as it is; only typed text is guessed
    const date = parseDate(f.date), amount = parseAmount(f.amount, f.amount === f.stored), currency = f.currency.trim().toUpperCase();
    if (!date) return setMsg({ text: tx('LEDGER_BAD_DATE') });
    if (!amount) return setMsg({ text: tx('LEDGER_BAD_AMOUNT') });
    if (!/^[A-Z]{3}$/.test(currency)) return setMsg({ text: tx('LEDGER_BAD_CURRENCY') });
    setBusy(true);
    try {
      await api('/api/ledger', { body: { ...f, stored: undefined, date, amount, currency } });
      setF({ ...blank(), date, kind: f.kind, currency, channel: f.channel }); setMsg(null); load();
    } catch (e) { fail(e); if (e.status === 409 || e.status === 404) load(); } finally { setBusy(false); } // changed or deleted in another window: the typed form kept, the list read again so Edit gives the fresh stamp
  };
  const edit = e => { setF({ ...e, stored: e.amount }); setMsg(null); window.scrollTo?.({ top: 0 }); document.getElementById('lg-amount')?.focus({ preventScroll: true }); };
  const remove = async e => { if (confirm(tx('LEDGER_DELETE_CONFIRM', show(e.amount), e.currency, e.date))) { await api('/api/ledger/' + encodeURIComponent(e.id), { method: 'DELETE' }).catch(fail); if (f.id === e.id) setF(blank()); load(); } };

  const exportCsv = () => {
    const url = URL.createObjectURL(new Blob([toCsv(shown)], { type: 'text/csv;charset=utf-8' }));
    const a = Object.assign(document.createElement('a'), { href: url, download: 'ledger.csv' });
    document.body.appendChild(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(url), 1000);
  };
  const importCsv = async file => {
    if (!file) return;
    const { rows, bad } = fromCsv(decodeCsv(await file.arrayBuffer()));
    if (bad.length) return setMsg({ text: tx('LEDGER_IMPORT_BAD', listed(bad.slice(0, 10))) });
    if (!rows.length) return setMsg({ text: tx('LEDGER_EMPTY') });
    try {
      const r = await api('/api/ledger/import', { body: rows }), skipped = rows.length - r.added; // the server leaves out rows it already has
      setMsg({ ok: true, text: skipped ? tx('LEDGER_IMPORTED_SKIPPED', r.added, skipped) : tx('LEDGER_IMPORTED', r.added) }); load();
    } catch (e) { fail(e); }
  };

  return <>
    <Card title={tx('LEDGER_TITLE')}>
      <ErrorBanner error={loadErr} onRetry={load} />
      <div className="grid">
        <Field label={tx('LEDGER_DATE')}><Text id="lg-date" type="date" value={f.date} onChange={set('date')} /></Field>
        <Field label={tx('LEDGER_KIND')}><Select id="lg-kind" value={f.kind} onChange={set('kind')} options={[['in', tx('LEDGER_IN')], ['out', tx('LEDGER_OUT')]]} /></Field>
        <Field label={tx('LEDGER_AMOUNT')}><Text id="lg-amount" inputMode="decimal" value={f.amount} onChange={set('amount')} placeholder="1.234.567" /></Field>
        <Field label={tx('LEDGER_CURRENCY')}><Text id="lg-currency" maxLength="3" value={f.currency} onChange={set('currency')} placeholder="VND" /></Field>
        <Field label={tx('LEDGER_CHANNEL')}><Text id="lg-channel" list="lg-channels" maxLength="80" value={f.channel} onChange={set('channel')} /></Field>
        <Field label={tx('LEDGER_CATEGORY')}><Text id="lg-category" list="lg-cats" maxLength="80" value={f.category} onChange={set('category')} /></Field>
      </div>
      <datalist id="lg-channels">{channels.map(c => <option key={c} value={c} />)}</datalist>
      <datalist id="lg-cats">{CATEGORIES.map(c => <option key={c} value={tx(c)} />)}</datalist>
      <label className="f" htmlFor="lg-note">{tx('LEDGER_NOTE')}</label><Text id="lg-note" maxLength="500" value={f.note} onChange={set('note')} />
      <Toolbar style={{ marginTop: 12 }} left={<>
        <Button variant="primary" id="lg-save" busy={busy} onClick={save}>{f.id ? tx('LEDGER_SAVE') : tx('LEDGER_ADD')}</Button>
        {f.id && <Button size="sm" onClick={() => setF(blank())}>{tx('LEDGER_CANCEL')}</Button>}
      </>} />
      <Msg msg={msg} />
      <p className="hint">{tx('LEDGER_HINT')}</p>
    </Card>

    <Card title={tx('LEDGER_FILTER')}>
      <div className="grid">
        <Field label={tx('LEDGER_FROM')}><Text type="date" value={flt.from} onChange={setFilter('from')} /></Field>
        <Field label={tx('LEDGER_TO')}><Text type="date" value={flt.to} onChange={setFilter('to')} /></Field>
        <Field label={tx('LEDGER_CHANNEL')}><Select value={flt.channel} aria-label={named(tx('LEDGER_FILTER'), tx('LEDGER_CHANNEL'))} onChange={setFilter('channel')} options={[['', tx('LEDGER_ALL')], ...channels.map(c => [c, c])]} /></Field>
        <Field label={tx('LEDGER_KIND')}><Select value={flt.kind} aria-label={named(tx('LEDGER_FILTER'), tx('LEDGER_KIND'))} onChange={setFilter('kind')} options={[['', tx('LEDGER_ALL')], ['in', tx('LEDGER_IN')], ['out', tx('LEDGER_OUT')]]} /></Field>
      </div>
      <Toolbar style={{ marginTop: 12 }} left={<Button size="sm" id="lg-export" disabled={!shown.length} onClick={exportCsv}>{tx('LEDGER_EXPORT')}</Button>} />
      <label className="f" htmlFor="lg-import">{tx('LEDGER_IMPORT')}</label>
      <input id="lg-import" type="file" accept=".csv,text/csv" onChange={e => { importCsv(e.target.files[0]); e.target.value = ''; }} />
      <ExcelBar list="ledger" onDone={load} />
    </Card>

    <Totals title={tx('LEDGER_BY_MONTH')} rows={byMonth} first={tx('LEDGER_MONTH')} />
    <Totals title={tx('LEDGER_BY_CHANNEL')} rows={byChannel} first={tx('LEDGER_CHANNEL')} empty={tx('LEDGER_NO_CHANNEL')} />

    <Card title={tx('LEDGER_ENTRIES')}>
      {shown.length > 0 && find}
      {shown.length ? <Wide label={tx('LEDGER_ENTRIES')}><table className="tbl lt"><tbody>
        <tr><th>{tx('LEDGER_DATE')}</th><th>{tx('LEDGER_KIND')}</th><th style={{ textAlign: 'right' }}>{tx('LEDGER_AMOUNT')}</th><th>{tx('LEDGER_CHANNEL')}</th><th>{tx('LEDGER_CATEGORY')}</th><th aria-label={tx('ACTIONS')} /></tr>
        {rows.map(e => <tr key={e.id}>
          <td>{e.date}</td><td><StatusBadge tone={e.kind === 'in' ? 'ok' : 'warn'}>{e.kind === 'in' ? tx('LEDGER_IN') : tx('LEDGER_OUT')}</StatusBadge></td><td style={{ textAlign: 'right' }}>{show(e.amount)} {e.currency}</td>
          <td style={WRAP} translate="no">{e.channel}</td><td style={WRAP} translate="no">{e.category}{e.note && <><br /><span className="hint">{e.note}</span></>}</td>
          <td className="act"><Button size="sm" aria-label={`${tx('LEDGER_EDIT')} ${e.date} ${show(e.amount)} ${e.currency}`} onClick={() => edit(e)}>{tx('LEDGER_EDIT')}</Button> <Button size="sm" variant="danger" aria-label={`${tx('LEDGER_DELETE')} ${e.date} ${show(e.amount)} ${e.currency}`} onClick={() => remove(e)}>{tx('LEDGER_DELETE')}</Button></td>
        </tr>)}
      </tbody></table></Wide> : <Empty>{tx('LEDGER_EMPTY')}</Empty>}
      {more}
    </Card>
  </>;
}

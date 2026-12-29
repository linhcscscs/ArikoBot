/* Excel (.xlsx) of one list (ledger | products | posts | channels), through /api/excel/{list}: export, template download and import of a file,
   and the in-app sheet (ExcelSheet.jsx) opened with what the app holds, the template or a file, to edit and check before importing. */
import { useId, useRef, useState } from 'react';
import { tx, fromServer } from '../i18n/core.js';
import { api, responseError } from '../lib/api.js';
import ExcelSheet, { saveAnswer, sheetLang } from './ExcelSheet.jsx';

const SHOWN = 20; // refused rows listed; the rest is one "and N more" line

export default function ExcelBar({ list, onDone }) {
  const id = useId();
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState(null);
  const [sheet, setSheet] = useState(null); // { columns, rows, problems? } of the open sheet
  const opening = useRef(false);
  const lang = sheetLang();

  const run = async work => {
    setBusy(true); setMsg(null);
    try { await work(); } catch (e) { setMsg({ err: e.message }); } finally { setBusy(false); }
  };
  const save = (path, name) => run(async () => saveAnswer(await fetch(`/api/excel/${list}${path}?lang=${encodeURIComponent(lang)}`), name));
  const send = file => file && run(async () => {
    const fd = new FormData(); fd.set('file', file, 'sheet.xlsx');
    setMsg(await api(`/api/excel/${list}?lang=${encodeURIComponent(lang)}`, { body: fd }));
    onDone?.();
  });
  /* the sheet opens without switching the buttons off, so the focus stays on the one that opened it and comes back there when it closes */
  const open = async load => {
    if (opening.current) return;
    opening.current = true; setMsg(null);
    try { setSheet(await load()); } catch (e) { setMsg({ err: e.message }); } finally { opening.current = false; }
  };
  const read = blob => { const fd = new FormData(); fd.set('file', blob, 'sheet.xlsx'); return api(`/api/excel/${list}/read?lang=${encodeURIComponent(lang)}`, { body: fd }); };
  const openTemplate = async () => {
    const r = await fetch(`/api/excel/${list}/template?lang=${encodeURIComponent(lang)}`);
    if (!r.ok) throw responseError(r, await r.text());
    return read(await r.blob());
  };

  return <div className="excelbar">
    <div className="pathrow" style={{ marginTop: 12, flexWrap: 'wrap', gap: 8 }}>
      <button type="button" className="pick" disabled={busy} onClick={() => save('', `${list}.xlsx`)}>{tx('EXCEL_EXPORT')}</button>
      <button type="button" className="pick" disabled={busy} onClick={() => save('/template', `${list}-mau.xlsx`)}>{tx('EXCEL_TEMPLATE')}</button>
    </div>
    <label className="f" htmlFor={id}>{tx('EXCEL_IMPORT')}</label>
    <input id={id} type="file" disabled={busy} accept=".xlsx,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
      onChange={e => { send(e.target.files[0]); e.target.value = ''; }} />
    <p className="hint">{tx('EXCEL_TEMPLATE_HINT')}</p>
    <div className="pathrow" style={{ marginTop: 12, flexWrap: 'wrap', gap: 8 }}>
      <button type="button" className="pick excel-open" onClick={() => open(() => api(`/api/excel/${list}/rows?lang=${encodeURIComponent(lang)}`))}>{tx('EXCEL_OPEN')}</button>
      <button type="button" className="pick excel-open-template" onClick={() => open(openTemplate)}>{tx('EXCEL_OPEN_TEMPLATE')}</button>
    </div>
    <label className="f" htmlFor={id + 'o'}>{tx('EXCEL_OPEN_FILE')}</label>
    <input id={id + 'o'} className="excel-open-file" type="file" accept=".xlsx,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
      onChange={e => { const f = e.target.files[0]; e.target.value = ''; if (f) open(() => read(f)); }} />
    <div role="status">
      {msg?.err && <div className="res err">{msg.err}</div>}
      {msg?.refused && <div className={msg.refused.length ? 'res err' : 'res ok'}>
        {tx('EXCEL_IMPORTED', msg.added, msg.skipped, msg.refused.length)}
        {msg.notice && <div><b>{fromServer(msg.notice.code, msg.notice.args, msg.notice.text)}</b></div>}
        {msg.refused.slice(0, SHOWN).map(r => <div key={r.row}>{tx('EXCEL_REFUSED_ROW', r.row, fromServer(r.code, r.args, r.text))}</div>)}
        {msg.refused.length > SHOWN && <div>{tx('EXCEL_REFUSED_MORE', msg.refused.length - SHOWN)}</div>}
      </div>}
    </div>
    {sheet && <ExcelSheet list={list} data={sheet} onClose={() => setSheet(null)} onDone={onDone} />}
  </div>;
}

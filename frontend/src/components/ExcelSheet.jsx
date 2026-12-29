/* The in-app sheet of one list: a grid of text cells to read and edit a file, the template or what the app holds,
   then check it, import it (the same server path as a file) or save it as an .xlsx. Paste from Excel fills right and down.
   Keyboard: the grid is one Tab stop; arrow keys, Home / End and Page Up / Down move between cells, Enter, F2 or typing edits a cell,
   Enter keeps the edit and goes down, Escape gives the old text back, Tab leaves the grid. */
import { useEffect, useMemo, useRef, useState } from 'react';
import { tx, fromServer } from '../i18n/core.js';
import { api, responseError } from '../lib/api.js';
import { useDialog } from '../lib/dialog.js';
import './ExcelSheet.css';

export const sheetLang = () => document.documentElement.lang || 'vi'; // headers come in the language of the page

/* a file answer saved under its name */
export async function saveAnswer(r, name) {
  if (!r.ok) throw responseError(r, await r.text());
  const url = URL.createObjectURL(await r.blob());
  const a = Object.assign(document.createElement('a'), { href: url, download: name });
  document.body.appendChild(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(url), 1000);
}

const MAX = 5000; // the server's row cap (Xlsx.MaxRows)
const PAGE = 100; // shortcut: plain paging of 100 rows, no windowing; upgrade if a page of 100 inputs proves slow

export default function ExcelSheet({ list, data, onClose, onDone }) {
  const cols = data.columns, last = cols.length; // column `last` is the row's Delete button
  const [rows, setRows] = useState(() => data.rows.map(r => cols.map((_, c) => r[c] ?? '')));
  const [problems, setProblems] = useState(data.problems || []);
  const [page, setPage] = useState(0);
  const [msg, setMsg] = useState(null);
  const [busy, setBusy] = useState(false);
  const [at, setAt] = useState({ r: 0, c: 0 }); // the cell the grid's one Tab stop is on
  const [editing, setEditing] = useState(null); // { r, c, was }: the cell being edited and its text before
  const dirty = useRef(false), focusAt = useRef(false);
  const table = useRef(null);
  const close = () => { if (!dirty.current || confirm(tx('EXCEL_DISCARD_CONFIRM'))) onClose(); };
  const box = useDialog(true, close);

  const byRow = useMemo(() => {
    const m = new Map();
    for (const p of problems) m.set(p.row, [...(m.get(p.row) || []), fromServer(p.code, p.args, p.text)]);
    return m;
  }, [problems]);
  const pages = Math.max(1, Math.ceil(rows.length / PAGE)), from = Math.min(page, pages - 1) * PAGE, shown = rows.slice(from, from + PAGE);
  // the Tab stop: the active cell when it is on this page, else the first row of the page
  const stop = { r: at.r >= from && at.r < from + shown.length ? at.r : from, c: Math.min(at.c, last) };
  const cellOf = (r, c) => table.current?.querySelector(`[data-cell="${r}-${c}"]`);

  // after a move by keys the cell moved to gets the focus once it is drawn (it may be on another page)
  useEffect(() => { if (focusAt.current) { focusAt.current = false; cellOf(stop.r, stop.c)?.focus(); } });
  // an edit puts the caret at the end of the text
  useEffect(() => { if (editing) { const e = cellOf(editing.r, editing.c); e?.setSelectionRange?.(e.value.length, e.value.length); } }, [editing]);

  const move = (r, c) => {
    if (!rows.length) return;
    r = Math.max(0, Math.min(rows.length - 1, r)); c = Math.max(0, Math.min(last, c));
    setAt({ r, c }); setPage(Math.floor(r / PAGE)); focusAt.current = true;
  };

  const edit = f => { dirty.current = true; setRows(f); };
  const setCell = (r, c, v) => edit(old => old.map((row, i) => i === r ? row.map((x, j) => j === c ? v : x) : row));
  const blank = () => cols.map(() => '');
  const addRow = () => { if (busy) return; if (rows.length >= MAX) return setMsg({ text: tx('EXCEL_TOO_MANY_ROWS', String(MAX)) }); edit(old => [...old, blank()]); setPage(Math.floor(rows.length / PAGE)); setAt({ r: rows.length, c: 0 }); };
  // problems are numbered by row: a deleted row's later problems move up with their rows. The focus stays in the grid, on the row that took its place
  const delRow = r => {
    edit(old => old.filter((_, i) => i !== r)); setProblems(ps => ps.filter(p => p.row !== r + 1).map(p => p.row > r + 1 ? { ...p, row: p.row - 1 } : p));
    setEditing(null);
    if (rows.length > 1) { const n = Math.min(r, rows.length - 2); setAt({ r: n, c: last }); setPage(Math.floor(n / PAGE)); focusAt.current = true; }
    else table.current?.closest('.card')?.querySelector('.xs-add')?.focus();
  };

  /* text copied from Excel: tab between cells, newline between rows; fills from this cell to the right and down, adding rows up to MAX.
     Outside an edit any pasted text goes in: one value replaces the cell */
  const paste = (e, r, c) => {
    const text = e.clipboardData.getData('text'), on = editing?.r === r && editing?.c === c;
    if (on && !/[\t\n]/.test(text)) return;
    e.preventDefault();
    if (cols[c].readOnly) return;
    const lines = text.replace(/\r\n?/g, '\n').replace(/\n$/, '').split('\n').map(l => l.split('\t'));
    edit(old => {
      const next = old.map(x => [...x]);
      lines.forEach((cells, i) => {
        if (r + i >= MAX) return;
        while (next.length <= r + i) next.push(blank());
        cells.forEach((v, j) => { if (c + j < cols.length && !cols[c + j].readOnly) next[r + i][c + j] = v; });
      });
      return next;
    });
    if (r + lines.length > MAX) setMsg({ text: tx('EXCEL_TOO_MANY_ROWS', String(MAX)) });
  };

  const keys = (e, r, c) => {
    const k = e.key, open = editing?.r === r && editing?.c === c;
    if (e.nativeEvent.isComposing) return;
    if (open) {
      if (k === 'Escape') { e.preventDefault(); e.stopPropagation(); setCell(r, c, editing.was); setEditing(null); } // the dialog stays open
      else if (k === 'Enter') { e.preventDefault(); setEditing(null); move(r + 1, c); }
      else if (k === 'Tab') setEditing(null); // kept; Tab goes on out of the grid
      return;
    }
    const to = { ArrowUp: [r - 1, c], ArrowDown: [r + 1, c], ArrowLeft: [r, c - 1], ArrowRight: [r, c + 1], PageUp: [r - PAGE, c], PageDown: [r + PAGE, c],
      Home: e.ctrlKey ? [0, 0] : [r, 0], End: e.ctrlKey ? [rows.length - 1, last] : [r, last] }[k];
    if (to) { e.preventDefault(); return move(...to); }
    if (c === last || cols[c].readOnly) return; // Enter and Space press the Delete button
    if (k === 'Enter' || k === 'F2') { e.preventDefault(); setEditing({ r, c, was: rows[r][c] }); }
    else if (k === 'Delete' || k === 'Backspace') { e.preventDefault(); setCell(r, c, ''); }
    else if (k.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) { e.preventDefault(); setEditing({ r, c, was: rows[r][c] }); setCell(r, c, k); } // typing replaces the text, as in Excel
  };

  // the buttons are not switched off while the server works (that would drop the focus to the page): a press then does nothing
  const send = async (url, check) => {
    if (busy) return;
    setBusy(true); setMsg(null);
    try {
      const a = await api(url, { body: { rows } });
      if (check) { setProblems(a.problems); setMsg({ ok: true, text: tx('EXCEL_CHECKED', a.added, a.skipped, a.problems.filter(p => !p.soft).length) }); }
      else { setProblems(a.refused); setMsg({ ok: !a.refused.length, text: tx('EXCEL_IMPORTED', a.added, a.skipped, a.refused.length) }); dirty.current = false; onDone?.(); }
    } catch (e) { setMsg({ text: e.message }); } finally { setBusy(false); }
  };
  const saveFile = async () => {
    if (busy) return;
    setBusy(true); setMsg(null);
    try { await saveAnswer(await fetch(`/api/excel/${list}/file?lang=${encodeURIComponent(sheetLang())}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ rows }) }), `${list}.xlsx`); }
    catch (e) { setMsg({ text: e.message }); } finally { setBusy(false); }
  };
  const errors = problems.filter(p => !p.soft).length;

  return <div className="dlg" ref={box} role="dialog" aria-modal="true" aria-labelledby="xs-title" aria-describedby="xs-adds"><div className="card" style={{ width: 'min(1100px, 96vw)' }}>
    <h3 id="xs-title">{tx('EXCEL_SHEET')}</h3>
    <p className="hint" id="xs-adds">{tx('EXCEL_SHEET_ADDS')}</p>
    <p className="hint" id="xs-keys">{tx('EXCEL_GRID_HINT')}</p>
    <div className="xs-scroll">
      <table className="lt xs" ref={table} role="grid" aria-labelledby="xs-title" aria-describedby="xs-keys" aria-rowcount={rows.length + 1}><tbody>
        <tr aria-rowindex={1}><th>#</th>{cols.map(c => <th key={c.key}>{c.title}{c.required && <abbr title={tx('EXCEL_REQUIRED')}> *</abbr>}</th>)}<th aria-label={tx('ACTIONS')} /></tr>
        {shown.map((row, k) => {
          const r = from + k, n = r + 1, said = byRow.get(n), err = said ? `xs-err-${r}` : undefined;
          return <tr key={r} aria-rowindex={n + 1}>
            <td>{n}</td>
            {cols.map((c, j) => {
              const open = editing?.r === r && editing?.c === j;
              return <td key={c.key} className={open ? 'xs-edit' : undefined}><input value={row[j]} readOnly={c.readOnly || !open} aria-readonly={c.readOnly || undefined} aria-required={c.required || undefined}
                data-cell={`${r}-${j}`} tabIndex={stop.r === r && stop.c === j ? 0 : -1}
                aria-label={`${c.title} ${tx('EXCEL_ROW', String(n))}`} aria-invalid={said ? true : undefined} aria-describedby={err}
                onFocus={() => setAt({ r, c: j })} onBlur={() => open && setEditing(null)} onDoubleClick={() => !c.readOnly && !open && setEditing({ r, c: j, was: row[j] })}
                onChange={e => setCell(r, j, e.target.value)} onPaste={e => paste(e, r, j)} onKeyDown={e => keys(e, r, j)} /></td>;
            })}
            <td className="act"><button type="button" className="pick" data-cell={`${r}-${last}`} tabIndex={stop.r === r && stop.c === last ? 0 : -1} aria-label={tx('EXCEL_DELETE_ROW', String(n))}
              onFocus={() => setAt({ r, c: last })} onKeyDown={e => keys(e, r, last)} onClick={() => delRow(r)}>{tx('DELETE')}</button>
              {said && <div className="warn" id={err} style={{ minWidth: 220 }}>{said.join(' · ')}</div>}</td>
          </tr>;
        })}
      </tbody></table>
    </div>
    {pages > 1 && <div className="pathrow" style={{ marginTop: 8, gap: 8 }}>
      <button type="button" className="pick" disabled={from === 0} onClick={() => setPage(from / PAGE - 1)}>{tx('EXCEL_PREV_PAGE')}</button>
      <span className="hint">{tx('EXCEL_PAGE', String(from + 1), String(Math.min(from + PAGE, rows.length)), String(rows.length))}</span>
      <button type="button" className="pick" disabled={from / PAGE >= pages - 1} onClick={() => setPage(from / PAGE + 1)}>{tx('EXCEL_NEXT_PAGE')}</button>
    </div>}
    <div role="status">
      {msg ? <div className={'res ' + (msg.ok ? 'ok' : 'err')}>{msg.text}</div>
        : problems.length > 0 && <div className={'res ' + (errors ? 'err' : 'ok')}>{tx('EXCEL_CHECKED', rows.length - new Set(problems.map(p => p.row)).size, problems.length - errors, errors)}</div>}
    </div>
    <div className="pathrow" style={{ marginTop: 12, flexWrap: 'wrap', gap: 8 }}>
      <button type="button" className="pick xs-add" aria-disabled={busy} onClick={addRow}>{tx('EXCEL_ADD_ROW')}</button>
      <button type="button" className="pick xs-check" aria-disabled={busy} onClick={() => send(`/api/excel/${list}/rows?check=1`, true)}>{tx('EXCEL_CHECK')}</button>
      <button type="button" className="go xs-apply" aria-disabled={busy} onClick={() => send(`/api/excel/${list}/rows`, false)}>{tx('EXCEL_APPLY')}</button>
      <button type="button" className="pick xs-save" aria-disabled={busy} onClick={saveFile}>{tx('EXCEL_SAVE_FILE')}</button>
      <button type="button" className="pick xs-close" onClick={close}>{tx('EXCEL_CLOSE')}</button>
    </div>
  </div></div>;
}

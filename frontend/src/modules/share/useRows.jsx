/* A long table is drawn a part at a time: thousands of rows cost every key typed on the page. A search box over ALL rows stands in for the
   browser's Ctrl+F, which finds only the rows drawn. */
import { tx } from '../../i18n/core.js';
import { useMemo, useState } from 'react';

export const STEP = 200;

/* lower case, without accents (the Vietnamese d with a bar is d): "khoan so" finds "Khoản số" */
export const fold = s => String(s ?? '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/[\u0110\u0111]/g, 'd').toLowerCase();

/* list: all rows; text(row): what the search looks in (a function that does not change between draws); id: of the search box.
   rows: the found rows drawn so far; find: the search box; more: the button that draws the next ones (false when all are there);
   upTo(row): draws that row too, clearing a search that hides it */
export function useRows(list, text, id) {
  const [n, setN] = useState(STEP);
  const [find, setFind] = useState('');
  const key = fold(find).trim().replace(/\s+/g, ' ');
  // only while a search stands: a list read again every few seconds is not folded for nothing
  const found = useMemo(() => key ? list.filter(x => fold(text(x)).replace(/\s+/g, ' ').includes(key)) : list, [list, text, key]);
  const upTo = row => {
    let i = found.indexOf(row);
    if (i < 0) { setFind(''); i = list.indexOf(row); }
    setN(o => Math.max(o, i + 1));
  };
  return {
    rows: useMemo(() => found.slice(0, n), [found, n]), upTo,
    find: <div style={{ marginBottom: 10 }}>
      <label className="f" htmlFor={id}>{tx('SEARCH_ROWS')}</label>
      <input id={id} type="search" value={find} onChange={e => { setFind(e.target.value); setN(STEP); }} />
      <span className="hint" role="status">{key ? tx('ROWS_MATCH', found.length) : ''}</span>
    </div>,
    more: found.length > n && <button type="button" className="pick more-rows" style={{ marginTop: 10 }} onClick={() => setN(o => o + STEP)}>{tx('SHOW_MORE_ROWS', found.length - n)}</button>,
  };
}

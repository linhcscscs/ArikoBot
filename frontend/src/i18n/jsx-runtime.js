/* React's JSX runtime with the texts translated on the way (vite.config.js points the build here). */
import { Fragment, jsx as reactJsx, jsxs as reactJsxs } from 'react/jsx-runtime';
import { localize } from './props.js';

// a sentence with elements in it comes back as an array without keys: its parts never reorder, so give them their position
const keyed = list => Array.isArray(list) ? list.map((c, i) => c && typeof c === 'object' && c.key === null ? { ...c, key: 't' + i } : c) : list;

function make(type, props, key) {
  const p = localize(type, props);
  if (p !== props && p.children !== props.children && Array.isArray(p.children)) return reactJsx(type, { ...p, children: keyed(p.children) }, key);
  return (Array.isArray(p?.children) ? reactJsxs : reactJsx)(type, p, key);
}

export { Fragment };
export const jsx = make;
export const jsxs = make;

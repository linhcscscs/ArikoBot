/* The dev server's variant of the same. */
import { Fragment, jsxDEV as reactJsxDEV } from 'react/jsx-dev-runtime';
import { localize } from './props.js';

export { Fragment };
export const jsxDEV = (type, props, key, isStatic, source, self) => reactJsxDEV(type, localize(type, props), key, isStatic, source, self);

/* What gets translated on an element: its text, and the attributes a person reads. Only real DOM elements: components pass
   their words on to one. What the user typed (value, textarea content) is never touched. */
import { translate, translateChildren } from './core.js';

const ATTRIBUTES = ['placeholder', 'title', 'aria-label', 'alt'];

export function localize(type, props) {
  // translate="no" (the HTML attribute) marks what the user or a model wrote
  if (typeof type !== 'string' || !props || props.translate === 'no') return props;
  const out = { ...props };
  if (out.children !== undefined && type !== 'textarea') out.children = translateChildren(out.children);
  for (const name of ATTRIBUTES) if (typeof out[name] === 'string') out[name] = translate(out[name]);
  return out;
}

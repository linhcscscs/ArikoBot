/* The parents of the application, in the order of the rail (docs/design/ui-mockup-c.md). Each folder's index.js holds the
   pure metadata (id, labels, needs) and its pages.js the page components; this file joins them for the shell. A parent
   may take pages from another folder. A page's `needs` lists the downloadable parts of /api/modules it uses: 'lama'
   gates the page, 'lama?' one option in it. */
import home from './home/index.js';
import translate from './translate/index.js';
import voice from './voice/index.js';
import auto from './auto/index.js';
import share from './share/index.js';
import system from './system/index.js';
import homePages from './home/pages.js';
import translatePages from './translate/pages.js';
import voicePages from './voice/pages.js';
import autoPages from './auto/pages.js';
import sharePages from './share/pages.js';
import systemPages from './system/pages.js';
import { available, leaves } from '../lib/features.js';

const PAGES = { ...homePages, ...translatePages, ...voicePages, ...autoPages, ...sharePages, ...systemPages };
/* the pages stay out of the metadata modules (meta.js) so reading the tree never loads a page */
const withPages = node => {
  for (const f of node.features || []) if (PAGES[f.id]) f.Page = PAGES[f.id];
  for (const c of node.children || []) withPages(c);
  return node;
};
[home, translate, voice, auto, share, system].forEach(withPages);

export const MODULES = [home, translate, voice, auto, share, system];
export const features = m => leaves(m).filter(f => available(f.id));

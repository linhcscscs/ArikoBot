/* The parents of the application, in the order of the rail (docs/design/ui-mockup-c.md). Each folder's index.js lists its
   pages, grouped in children with { section } labels between them. A parent may take pages from another folder.
   A page's `needs` lists the downloadable parts of /api/modules it uses: 'lama' gates the page, 'lama?' one option in it. */
import home from './home/index.js';
import translate from './translate/index.js';
import voice from './voice/index.js';
import auto from './auto/index.js';
import share from './share/index.js';
import system from './system/index.js';
import { available, leaves } from '../lib/features.js';

export const MODULES = [home, translate, voice, auto, share, system];
export const features = m => leaves(m).filter(f => available(f.id));

/* Pure page metadata (ids, labels, needs): every folder's index.js holds data only, no Page component is imported here.
   The chat window, the features card and the shell read the tree from this file, so they never import modules/index.js
   (which pulls the pages in) and no import cycle is left between a page and the tree. */
import home from './home/index.js';
import translate from './translate/index.js';
import voice from './voice/index.js';
import auto from './auto/index.js';
import share from './share/index.js';
import system from './system/index.js';

export const MODULES = [home, translate, voice, auto, share, system];

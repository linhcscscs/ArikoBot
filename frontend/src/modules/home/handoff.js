/* What one page hands to another through the app's navigation (go(id)), kept here because it is not a setting:
   - a source dropped or chosen on the overview ({ files: File[] }) that the Video page can read once with takeSource();
   - a job the Jobs page should open when it is shown, read with takeOpen().
   A link needs no helper: the Video page already takes { srcMode: 'link', url } through setVideoPatch of the app context. */
let source = null, open = null;
export const setSource = s => { source = s; };
export const takeSource = () => { const s = source; source = null; return s; };
export const setOpen = id => { open = id; };
export const peekOpen = () => open;
export const takeOpen = () => { const id = open; open = null; return id; };

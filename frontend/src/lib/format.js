/* Shared number and date helpers: the page's language is set on <html lang> (i18n/index.js), not the browser's. */
export const lang = () => document.documentElement.lang || 'vi';

/* a number typed into an input, or the default when it is not a number */
export const num = (x, d) => { const v = Number.parseFloat(x); return Number.isFinite(v) ? v : d; };

/* a count in the page's language, '—' when it has no value */
export const numText = v => v == null ? '—' : Number(v).toLocaleString(lang());

/* a date and time as the page's language writes it; empty when there is none */
export const when = (t, opts) => t ? new Date(t).toLocaleString(lang(), opts) : '';
/* the compact form used in the job lists */
export const whenShort = t => when(t, { dateStyle: 'short', timeStyle: 'short' });

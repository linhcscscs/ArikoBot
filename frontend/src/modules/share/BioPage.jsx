/* Trang link (link in bio): the user edits one page of links; buildBio (lib/bio.js) turns it into ONE static index.html to host anywhere. */
import { tx, named } from '../../i18n/core.js';
import { useEffect, useMemo, useRef, useState } from 'react';
import { api } from '../../lib/api.js';
import { Card, Field, Select, Text, Area, Check, Msg } from '../../components/ui.jsx';
import { DEFAULT, LOOKS, MAX_AVATAR, MAX_THUMB, buildBio, contrast, dataImage, isColor, safeUrl, textOn } from '../../lib/bio.js';

/* a picture from this machine, decoded and drawn again as a small raster, so what is stored is a real image whatever the file claimed to be */
const readImage = (file, side, max) => new Promise((resolve, reject) => {
  const bad = () => reject(new Error(tx('BIO_BAD_IMAGE')));
  if (!file || file.size > 10_000_000) return bad();
  const reader = new FileReader();
  reader.onerror = bad;
  reader.onload = () => {
    const img = new Image();
    img.onerror = bad;
    img.onload = () => {
      const k = Math.min(1, side / Math.max(img.width, img.height, 1)), c = document.createElement('canvas');
      c.width = Math.max(1, Math.round(img.width * k)); c.height = Math.max(1, Math.round(img.height * k));
      c.getContext('2d').drawImage(img, 0, 0, c.width, c.height);
      for (const [type, q] of [['image/png'], ['image/jpeg', 0.85], ['image/jpeg', 0.6]]) { const u = c.toDataURL(type, q); if (dataImage(u, max)) return resolve(u); }
      reject(new Error(tx('BIO_IMAGE_TOO_BIG')));
    };
    img.src = reader.result;
  };
  reader.readAsDataURL(file);
});

const host = url => { try { return new URL(url).hostname.replace(/^www\./, ''); } catch { return url; } };

export default function BioPage({ active }) {
  const [def, setDef] = useState(DEFAULT);
  const [paste, setPaste] = useState('');
  const [products, setProducts] = useState(null); // null: the product book is not there, the picker stays hidden
  const [pick, setPick] = useState('');
  const [msg, setMsg] = useState(null);
  const [badPaste, setBadPaste] = useState(false); // said under the box, not by the Save button far below
  const loaded = useRef(false), was = useRef(undefined);
  const fail = e => setMsg({ text: e.message });
  const set = k => value => setDef(o => ({ ...o, [k]: value }));
  const html = useMemo(() => buildBio(def), [def]);

  useEffect(() => {
    if (!active) return;
    // once: coming back to the page must not throw away what was typed and not saved yet
    if (!loaded.current) { loaded.current = true; api('/api/bio').then(saved => { was.current = JSON.stringify(saved); if (saved) setDef({ ...DEFAULT(), ...saved }); }).catch(e => { loaded.current = false; fail(e); }); }
    api('/api/products').then(p => setProducts(Array.isArray(p) ? p.filter(x => safeUrl(x.url)) : null)).catch(() => setProducts(null));
  }, [active]);

  const setLink = (i, patch) => setDef(o => ({ ...o, links: o.links.map((l, j) => j === i ? { ...l, ...patch } : l) }));
  const move = (i, d) => setDef(o => { const a = [...o.links], j = i + d; if (j < 0 || j >= a.length) return o; [a[i], a[j]] = [a[j], a[i]]; return { ...o, links: a }; });
  const drop = i => setDef(o => ({ ...o, links: o.links.filter((_, j) => j !== i) }));
  const add = link => setDef(o => ({ ...o, links: [...o.links, { label: '', url: '', note: '', image: '', on: true, ...link }] }));
  const addPasted = () => {
    const url = safeUrl(paste);
    if (!url) return setBadPaste(true);
    add({ url, label: host(url) }); setPaste(''); setBadPaste(false);
  };
  const addProduct = () => { const p = products?.find(x => x.id === pick) || products?.[0]; if (p) add({ url: safeUrl(p.url), label: p.name, note: p.shop || '' }); };
  const image = (file, side, max, apply) => readImage(file, side, max).then(u => { apply(u); setMsg(null); }).catch(fail);

  /* the page as the app had it when this form was filled: saved in another window since, it is asked before being replaced (no:
     that copy is shown instead) */
  const save = async () => {
    try {
      const now = await api('/api/bio');
      if (JSON.stringify(now) !== was.current && !confirm(tx('BIO_CHANGED_ELSEWHERE'))) { was.current = JSON.stringify(now); setDef(now ? { ...DEFAULT(), ...now } : DEFAULT()); return setMsg(null); }
      await api('/api/bio', { method: 'PUT', body: def }); was.current = JSON.stringify(def); /* kept as it was sent */ setMsg({ ok: true, text: tx('BIO_SAVED') });
    } catch (e) { fail(e); }
  };
  const toFolder = async () => { try { const r = await api('/api/bio/save', { body: { html } }); setMsg({ ok: true, text: tx('BIO_SAVED_TO', r.path) }); } catch (e) { fail(e); } };
  const download = () => {
    const url = URL.createObjectURL(new Blob([html], { type: 'text/html;charset=utf-8' }));
    const a = Object.assign(document.createElement('a'), { href: url, download: 'index.html' });
    document.body.appendChild(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(url), 1000);
  };

  const accent = isColor(def.accent) ? def.accent : '#0a7a5a';
  const uses = def.look === 'accent' || def.look === 'large';

  return <>
    <Card title={tx('BIO_TITLE')}>
      <Field label={tx('BIO_PAGE_TITLE')}><Text id="bio-title" maxLength="120" value={def.title} onChange={set('title')} /></Field>
      <label className="f" htmlFor="bio-intro">{tx('BIO_INTRO')}</label><Area id="bio-intro" rows="2" maxLength="500" value={def.intro} onChange={set('intro')} />
      <label className="f" htmlFor="bio-avatar">{tx('BIO_AVATAR')}</label>
      <input id="bio-avatar" type="file" accept="image/*" onChange={e => { image(e.target.files[0], 256, MAX_AVATAR, set('avatar')); e.target.value = ''; }} />
      {def.avatar && <p><img src={def.avatar} alt="" width="64" height="64" style={{ borderRadius: '50%', objectFit: 'cover' }} /> <button type="button" className="pick" onClick={() => set('avatar')('')}>{tx('BIO_REMOVE_PICTURE')}</button></p>}
      <div className="grid" style={{ marginTop: 12 }}>
        <Field label={tx('BIO_LOOK')}><Select id="bio-look" value={def.look} onChange={set('look')}
          options={LOOKS.map(l => [l, tx({ light: 'BIO_LOOK_LIGHT', dark: 'BIO_LOOK_DARK', accent: 'BIO_LOOK_ACCENT', large: 'BIO_LOOK_LARGE' }[l])])} /></Field>
        {uses && <Field label={tx('BIO_ACCENT')}><input id="bio-accent" type="color" value={accent} onChange={e => set('accent')(e.target.value)} style={{ width: '100%', height: 38 }} /></Field>}
      </div>
      {uses && <p className="hint">{tx('BIO_CONTRAST', textOn(accent) === '#000000' ? tx('BIO_BLACK') : tx('BIO_WHITE'), contrast(accent, textOn(accent)).toFixed(1))}</p>}
      <div className="checks" style={{ marginTop: 12 }}><Check checked={def.disclosureOn} onChange={set('disclosureOn')}>{tx('BIO_DISCLOSURE_ON')}</Check></div>
      {def.disclosureOn && <><label className="f" htmlFor="bio-disc">{tx('BIO_DISCLOSURE')}</label><Area id="bio-disc" rows="2" maxLength="500" value={def.disclosure} onChange={set('disclosure')} /></>}
    </Card>

    <Card title={tx('BIO_LINKS')}>
      <label className="f" htmlFor="bio-paste">{tx('BIO_ADD_LINK')}</label>
      <div className="pathrow">
        <Text id="bio-paste" type="url" value={paste} onChange={v => { setPaste(v); setBadPaste(false); }} aria-invalid={badPaste} placeholder="https://…" onKeyDown={e => e.key === 'Enter' && addPasted()} />
        <button type="button" className="pick" id="bio-add" onClick={addPasted}>{tx('BIO_ADD')}</button>
      </div>
      {badPaste && <p className="warn" id="bio-paste-bad" role="alert">{tx('BIO_BAD_URL')}</p>}
      {products?.length > 0 && <div className="pathrow" style={{ marginTop: 10 }}>
        <Select aria-label={tx('BIO_FROM_PRODUCTS')} translate="no" value={pick || products[0].id} onChange={setPick} options={products.map(p => [p.id, p.name])} />
        <button type="button" className="pick" onClick={addProduct}>{tx('BIO_FROM_PRODUCTS')}</button>
      </div>}
      {def.links.length === 0 && <p className="hint">{tx('BIO_NO_LINKS')}</p>}
      {def.links.map((l, i) => { const of = x => named(x, tx('BIO_LINK_N', i + 1)); return <fieldset key={i} style={{ marginTop: 12, border: '1px solid var(--line)', borderRadius: 8, padding: 12 }}>
        <legend>{tx('BIO_LINK_N', i + 1)}</legend>
        <div className="grid">
          <Field label={tx('BIO_LABEL')}><Text maxLength="120" aria-label={of(tx('BIO_LABEL'))} value={l.label} onChange={v => setLink(i, { label: v })} /></Field>
          <Field label={tx('BIO_URL')}><Text type="url" aria-label={of(tx('BIO_URL'))} value={l.url} onChange={v => setLink(i, { url: v })} aria-invalid={!!l.url && !safeUrl(l.url)} /></Field>
          <Field label={tx('BIO_NOTE')}><Text maxLength="200" aria-label={of(tx('BIO_NOTE'))} value={l.note} onChange={v => setLink(i, { note: v })} /></Field>
        </div>
        {l.url && !safeUrl(l.url) && <p className="warn">{tx('BIO_BAD_URL')}</p>}
        <Field label={tx('BIO_THUMB')}><input type="file" accept="image/*" aria-label={of(tx('BIO_THUMB'))} onChange={e => { image(e.target.files[0], 80, MAX_THUMB, u => setLink(i, { image: u })); e.target.value = ''; }} /></Field>
        {l.image && <p><img src={l.image} alt="" width="40" height="40" style={{ borderRadius: 8, objectFit: 'cover' }} /> <button type="button" className="pick" aria-label={of(tx('BIO_REMOVE_PICTURE'))} onClick={() => setLink(i, { image: '' })}>{tx('BIO_REMOVE_PICTURE')}</button></p>}
        <div className="checks" style={{ marginTop: 10, alignItems: 'center' }}>
          <Check checked={l.on !== false} aria-label={of(tx('BIO_ON'))} onChange={v => setLink(i, { on: v })}>{tx('BIO_ON')}</Check>
          <button type="button" className="pick" disabled={i === 0} aria-label={of(tx('BIO_UP'))} onClick={() => move(i, -1)}>{tx('BIO_UP')}</button>
          <button type="button" className="pick" disabled={i === def.links.length - 1} aria-label={of(tx('BIO_DOWN'))} onClick={() => move(i, 1)}>{tx('BIO_DOWN')}</button>
          <button type="button" className="pick" aria-label={of(tx('BIO_REMOVE'))} onClick={() => drop(i)}>{tx('BIO_REMOVE')}</button>
        </div>
      </fieldset>; })}
    </Card>

    <Card title={tx('BIO_PREVIEW')}>
      <iframe title={tx('BIO_PREVIEW')} sandbox="" srcDoc={html} style={{ width: '100%', maxWidth: 420, height: 560, border: '1px solid var(--line)', borderRadius: 8, background: '#fff', display: 'block' }} />
      <div className="pathrow" style={{ marginTop: 12, flexWrap: 'wrap' }}>
        <button type="button" className="go" id="bio-save" onClick={save}>{tx('BIO_SAVE')}</button>
        <button type="button" className="pick" id="bio-folder" onClick={toFolder}>{tx('BIO_SAVE_FOLDER')}</button>
        <button type="button" className="pick" id="bio-download" onClick={download}>{tx('BIO_DOWNLOAD')}</button>
      </div>
      <Msg msg={msg} />
      <p className="hint">{tx('BIO_HINT')}</p>
    </Card>
  </>;
}

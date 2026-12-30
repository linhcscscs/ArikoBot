/* A comment under a post that is online: a post of the list, or (no post) any post of a connected account, added to the list by its link. */
import { tx, fromServer } from '../../i18n/core.js';
import { useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api } from '../../lib/api.js';
import { useDialog } from '../../lib/dialog.js';
import { Field, Select, Text, Area, Msg } from '../../components/ui.jsx';
import LinkInsert from './LinkInsert.jsx';
import { PLATFORMS, withLink } from './social.js';

/* unsure: the error codes of a post, or of its comment, that may be online already (PostPage's UNSURE) */
export default function CommentDialog({ post, unsure = [], onClose, onDone }) {
  const { draft } = useApp();
  const adding = !post;
  const [v, setV] = useState({ platform: 'youtube', url: '', comment: '' });
  const [msg, setMsg] = useState(null);
  const [busy, setBusy] = useState(false);
  const [locked, setLocked] = useState(false); // the result of the comment just sent is unknown: it is not sent again from here
  // the post's last comment may be online: said here, asked before sending, sent with sure and the try the list showed (the server refuses otherwise)
  const doubt = post?.status === 'done' && post.commentStatus === 'error' && unsure.includes(post.errorCode) ? fromServer(post.errorCode, post.errorArgs, post.error) : '';
  const box = useDialog(true, onClose);
  const set = k => value => setV(o => ({ ...o, [k]: value }));

  const send = async () => {
    if (doubt && !confirm(`${doubt}\n\n${tx('SEND_COMMENT_ANYWAY')}`)) return;
    setBusy(true);
    try {
      const r = adding ? await api('/api/social/comment', { body: { platform: v.platform, url: v.url, comment: v.comment } })
        : await api(`/api/social/posts/${post.id}/comment${doubt ? `?sure=true&seen=${post.tries ?? 0}` : ''}`, { body: { comment: v.comment } });
      onDone();
      if (r.commentStatus === 'error') { setLocked(unsure.includes(r.errorCode)); setMsg({ text: fromServer(r.errorCode, r.errorArgs, r.error) }); } else onClose();
    } catch (e) { setMsg({ text: e.message }); } finally { setBusy(false); }
  };

  return <div className="dlg" ref={box} role="dialog" aria-modal="true" aria-labelledby="cm-title" id="cm-dialog"><div className="card">
    <h3 id="cm-title">{adding ? tx('ADD_EXISTING_POST') : tx('COMMENT_UNDER_POST')}</h3>
    {adding ? <>
      <Field label={tx('PLATFORM')}><Select id="cm-platform" value={v.platform} onChange={set('platform')} options={Object.entries(PLATFORMS)} /></Field>
      <Field label={tx('POST_LINK')}><Text id="cm-url" type="url" value={v.url} onChange={set('url')} placeholder="https://…" /></Field>
      <p className="hint">{tx('ONLY_POSTS_OF_CONNECTED_ACCOUNT')}</p>
    </> : <p className="hint" translate="no">{PLATFORMS[post.platform] || post.platform} · {post.title || post.link || post.remoteId}</p>}
    <Field label={adding ? tx('COMMENT_EMPTY_ONLY_ADD') : tx('COMMENT')}><Area id="cm-text" rows="4" maxLength="2000" value={v.comment} onChange={set('comment')} /></Field>
    <LinkInsert id="cm" product={draft.url} platform={post?.platform || v.platform} postId={post?.remoteId || ''} postLink={post?.link || ''} onLink={r => setV(o => ({ ...o, comment: withLink(o.comment, r) }))} />
    {doubt && !locked && <p className="warn" id="cm-unsure">{doubt}</p>}
    <Msg msg={msg} />
    <div className="pathrow" style={{ marginTop: 12 }}>
      <button type="button" className="go" id="cm-send" disabled={busy || locked} onClick={send}>{adding ? tx('ADD') : tx('SEND')}</button>
      <button type="button" className="pick" onClick={onClose}>{tx('CANCEL')}</button>
    </div>
  </div></div>;
}

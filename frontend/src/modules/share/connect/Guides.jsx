import { tx } from '../../../i18n/core.js';
const A = ({ href, children }) => <a href={href} target="_blank" rel="noopener noreferrer">{children}</a>;
const Guide = ({ title, children }) => <details><summary>{title}</summary>{children}</details>;

export const YouTubeGuide = ({ redirect }) => <>
  <Guide title={tx('HOW_GET_CLIENT_ID_ONE_TIME')}>
    <ol className="hint">
      <li>{tx('OPEN_AND_CREATE_A_PROJECT', <A href="https://console.cloud.google.com/">Google Cloud Console</A>)}</li>
      <li>{tx('APIS_SERVICES_LIBRARY_ENABLE', <b>YouTube Data API v3</b>)}</li>
      <li>{tx('OAUTH_CONSENT_SCREEN_EXTERNAL_TYPE_ADD')}</li>
      <li>{tx('CREDENTIALS_CREATE_CREDENTIALS_OAUTH_CLIENT_ID', <b>Desktop app</b>)}</li>
      <li>{tx('PASTE_CLIENT_ID_CLIENT_SECRET_BELOW')}</li>
    </ol>
    <p className="hint">{tx('APP_SIGN_CALLBACK_ADDRESS_DESKTOP_APP', <code>{redirect}</code>)}</p>
  </Guide>
  <p className="warn">{tx('GOOGLE_LIMITS_IF_PROJECT_NOT_VERIFIED')}</p>
</>;

export const FacebookGuide = () => <Guide title={tx('HOW_GET_PAGE_ID_TOKEN_ONE')}>
  <ol className="hint">
    <li>{tx('MUST_ADMIN_PAGE_POSTING_PERSONAL_PROFILE')}</li>
    <li>{tx('GO_CREATE_APP', <A href="https://developers.facebook.com/apps/">Meta for Developers</A>)}</li>
    <li>{tx('OPEN_CHOOSE_APP_ADD_PERMISSIONS_THEN', <A href="https://developers.facebook.com/tools/explorer/">Graph API Explorer</A>, <code>pages_show_list</code>, <code>pages_read_engagement</code>, <code>pages_manage_posts</code>, <code>pages_manage_engagement</code>)}</li>
    <li>{tx('EXCHANGE_LONG_LIVED_TOKEN_AT_EXTEND', <A href="https://developers.facebook.com/tools/debug/accesstoken/">Access Token Debugger</A>, <code>me/accounts</code>, <code>id</code>, <code>access_token</code>)}</li>
    <li>{tx('POST_INSTAGRAM_TOO_SWITCH_INSTAGRAM_PROFESSIONAL', <code>instagram_basic</code>, <code>instagram_content_publish</code>, <code>instagram_manage_comments</code>)}</li>
    <li>{tx('PASTE_THOSE_TWO_VALUES_BELOW')}</li>
  </ol>
</Guide>;

export const ThreadsGuide = () => <Guide title={tx('HOW_GET_TOKEN_ONE_TIME_SETUP')}>
  <ol className="hint">
    <li>{tx('CREATE_APP_USE_CASE', <A href="https://developers.facebook.com/apps/">Meta for Developers</A>, <b>Access the Threads API</b>)}</li>
    <li>{tx('ADD_PERMISSIONS_ADD_ACCOUNT_AS_THREADS', <code>threads_basic</code>, <code>threads_content_publish</code>, <code>threads_manage_replies</code>)}</li>
    <li>{tx('APPS_THREADS_SETTINGS_OPEN_USER_TOKEN')}</li>
  </ol>
</Guide>;

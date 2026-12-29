// Desktop version: runs the same ASP.NET Core server hidden (no console window) and shows the UI in its own window.
// The web version (VideoTranslator.exe + browser) stays as it is; both use the same data folder and port.
// One server per data folder: when the web version already runs, on whatever port, the window shows that server.
const { ipcMain, app, BrowserWindow, Menu, shell, dialog, session, desktopCapturer } = require('electron');
const { spawn, execFileSync } = require('child_process');
const fs = require('fs');
const net = require('net');
const path = require('path');

// installed layout: <install>\desktop\VideoTranslator Desktop.exe beside <install>\VideoTranslator.exe
const serverExe = process.env.VT_SERVER || path.join(path.dirname(process.execPath), '..', 'VideoTranslator.exe');
// the port stays the same between runs: saved UI settings (localStorage) and the YouTube redirect URI depend on it
const wanted = Number(process.env.VT_PORT) || 5000;
let server = null, win = null, origin = '', quitting = false;

const local = port => `http://127.0.0.1:${port}`;
const sleep = ms => new Promise(r => setTimeout(r, ms));
// `data`: also require that it runs on this data folder (asked where nothing but the port says it is ours)
const isOurs = async (at, data) => {
  try {
    const r = await fetch(at + '/api/config', { signal: AbortSignal.timeout(1500) }), config = r.ok && await r.json();
    return !!config && 'dataDir' in config && (!data || path.resolve(String(config.dataDir)).toLowerCase() === path.resolve(data).toLowerCase());
  } catch { return false; }
};
// as OneServer.Other in Program.cs: only http(s)://loopback:port is trusted, so a synced or shared data folder cannot point the window elsewhere
const loopback = at => {
  try { const u = new URL(at); return /^https?:$/.test(u.protocol) && ['127.0.0.1', 'localhost', '[::1]'].includes(u.hostname) && at.toLowerCase() === u.origin; } catch { return false; }
};
const listen = port => new Promise(done => {
  const s = net.createServer().once('error', () => done(0))
    .listen(port, '127.0.0.1', () => { const p = s.address().port; s.close(() => done(p)); });
});

// The server's data folder, found the way the server finds it (JobRunner.DataDir and Root, Program.cs; keep in step with them):
// settings.user.json beside the exe wins over the environment; the default is data\ in the install folder
// (from the repository: beside the web project).
function dataDir() {
  const dir = path.dirname(serverExe), key = (o, k) => Object.entries(o || {}).find(([n]) => n.toLowerCase() === k.toLowerCase())?.[1];
  let saved; try { saved = JSON.parse(fs.readFileSync(path.join(dir, 'settings.user.json'), 'utf8').replace(/^\uFEFF/, '')); } catch { /* none */ }
  const set = k => key(key(saved, 'VideoTranslator'), k) || process.env['VideoTranslator__' + k];
  const root = set('Root') || (fs.existsSync(path.join(dir, 'python', 'requirements.txt')) ? dir : path.resolve(process.env.ASPNETCORE_CONTENTROOT || dir, '..'));
  return path.resolve(dir, set('DataDir') || path.join(root, 'data'));
}
// The address of the server that runs on this data folder, '' when there is none. That server holds server.lock in the folder open
// for its whole life and writes its address into it (OneServer in Program.cs); others may read the file, nobody else may write it.
async function running(seconds) {
  const lock = path.join(dataDir(), 'server.lock');
  for (const end = Date.now() + seconds * 1000; ; await sleep(300)) {
    // no file, or one that opens for writing: no server; an address in it is left from one that is gone
    try { fs.closeSync(fs.openSync(lock, 'r+')); return ''; } catch (e) { if (e.code !== 'EBUSY') return ''; }
    let at = ''; try { at = fs.readFileSync(lock, 'utf8').trim().replace(/\/+$/, ''); } catch { /* looks again */ }
    if (at && loopback(at) && await isOurs(at)) return at;
    if (Date.now() > end || quitting) return ''; // still empty (a server that is starting) or not answering: it had its time
  }
}

async function startServer() {
  // the web version is already running: show it, and leave it running on quit. Another data folder's server on that port is not ours
  if (await isOurs(local(wanted), dataDir())) return local(wanted);
  const other = await running(15);
  if (other) return other; // the same on another port: a second server on this data folder would refuse to start
  const port = await listen(wanted) || await listen(0);
  fs.mkdirSync(app.getPath('userData'), { recursive: true });
  const logFile = path.join(app.getPath('userData'), 'server.log');
  if (quitting) return 0; // closed while still looking: do not start a server nobody will stop
  const log = fs.openSync(logFile, 'w');
  server = spawn(serverExe, ['--urls', `http://127.0.0.1:${port}`, '--VideoTranslator:NoBrowser=1'],
    { cwd: path.dirname(serverExe), windowsHide: true, stdio: ['ignore', log, log] });
  let failed = '', refused = false;
  server.on('error', e => { failed = e.message; });
  server.on('exit', code => {
    failed ||= `máy chủ dừng (mã ${code})`;
    refused = code === 3; // OneServer.AlreadyRunning: another server took the data folder meanwhile, or the folder is not where dataDir() looks
    server = null;
    if (code === 0 && origin) app.quit();
    else if (!quitting && win && origin) { dialog.showErrorBox('Ariko Bot', `${failed}\nXem nhật ký: ${logFile}`); app.quit(); }
  });
  for (const until = Date.now() + 90000; Date.now() < until && !failed;) {
    if (await isOurs(local(port))) return local(port);
    await sleep(300);
  }
  if (refused) {
    // the refusing server names the running one in its message: AGENT_WORKFLOW_ALREADY_RUNNING_SAME_DATA: … (address)
    const said = /AGENT_WORKFLOW_ALREADY_RUNNING_SAME_DATA:.*\((https?:\/\/[^\s)]+?)\/*\)/.exec(fs.readFileSync(logFile, 'latin1'))?.[1];
    const at = said && await isOurs(said) ? said : await running(5);
    if (at) return at;
  }
  throw new Error(`${failed || 'máy chủ không trả lời'}\nXem nhật ký: ${logFile}`);
}

const openOutside = url => {
  if (!/^https?:\/\//i.test(url)) return; // never hand file: or custom schemes to the shell
  if (process.env.VT_EXTERNAL_LOG) fs.appendFileSync(process.env.VT_EXTERNAL_LOG, url + '\n'); // tests
  else shell.openExternal(url);
};
const ours = url => url === 'about:blank' || url.startsWith(origin + '/');

// Links to other sites (and Google sign-in, which refuses embedded windows) open in the user's browser.
app.on('web-contents-created', (_, contents) => {
  contents.setWindowOpenHandler(({ url }) => {
    if (ours(url)) return { action: 'allow', overrideBrowserWindowOptions: { show: url !== 'about:blank', autoHideMenuBar: true } };
    openOutside(url);
    return { action: 'deny' };
  });
  const guard = (e, url) => {
    if (ours(url)) return;
    e.preventDefault();
    openOutside(url);
    // a blank helper window (window.open then location = url) has nothing left to show
    if (win && contents !== win.webContents) BrowserWindow.fromWebContents(contents)?.destroy();
  };
  contents.on('will-navigate', guard);
  contents.on('will-redirect', guard);
});

// packaged: beside this file; from the repository: in assets/
const asset = name => [path.join(__dirname, name), path.join(__dirname, '../assets', name)].find(f => fs.existsSync(f));

async function confirmQuit(e) {
  e.preventDefault();
  let busy = false;
  if (server) {
    try {
      const jobs = await (await fetch(origin + '/api/jobs', { signal: AbortSignal.timeout(2000) })).json();
      busy = jobs.some(j => j.status === 'running' || j.status === 'queued');
    } catch { /* server not answering: nothing to protect */ }
  }
  if (busy && dialog.showMessageBoxSync(win, {
    type: 'warning', buttons: ['Ở lại', 'Thoát'], defaultId: 0, cancelId: 0,
    message: 'Đang có việc chạy dở. Thoát sẽ dừng việc đó.',
  }) === 0) return;
  win.destroy();
}

async function main() {
  Menu.setApplicationMenu(null);
  session.defaultSession.setPermissionRequestHandler((wc, permission, done, d) => done(d.requestingUrl.startsWith(origin + '/')));
  session.defaultSession.setPermissionCheckHandler((wc, permission, from) => from.replace(/\/$/, '') === origin);
  // live screen translation: only our own page may see the screen
  // (and, for live voice translation, hear what the computer plays)
  session.defaultSession.setDisplayMediaRequestHandler((request, done) => {
    if (request.securityOrigin.replace(/\/$/, '') !== origin) return done({});
    desktopCapturer.getSources({ types: ['screen'] }).then(sources => done({ video: sources[0], ...(request.audioRequested && { audio: 'loopback' }) }));
  });
  // the translation layer over the screen belongs to the main window: only it may draw, and it takes the layer with it
  const closeOverlay = require('./overlay.js')(e => win && e.sender === win.webContents && e.senderFrame.url.startsWith(origin + '/'), () => win);
  win = new BrowserWindow({
    icon: asset('icon.ico'),
    width: 1280, height: 860, minWidth: 760, minHeight: 520, backgroundColor: '#0b0f1e', title: 'Ariko Bot',
    autoHideMenuBar: true, // not throttled: screen translation goes on while another program is in front
    webPreferences: { contextIsolation: true, nodeIntegration: false, sandbox: true, backgroundThrottling: false, preload: path.join(__dirname, 'preload.js') },
  });
  // the Rust window replaces this one; this process stays for the server and comes back when that window closes
  ipcMain.on('vt-native', e => {
    if (!win || e.sender !== win.webContents || !e.senderFrame.url.startsWith(origin + '/')) return;
    win.hide();
    const look = setInterval(async () => {
      const running = await fetch(origin + '/api/native', { signal: AbortSignal.timeout(3000) }).then(r => r.json()).then(x => x.running, () => false);
      if (running && win && !win.isVisible()) return;
      clearInterval(look);
      win?.show();
    }, 1000);
  });
  win.webContents.on('did-start-navigation', (_, url, inPlace, isMain) => { if (isMain && !inPlace) closeOverlay(); });
  win.on('closed', () => { closeOverlay(); win = null; app.quit(); });
  await win.loadFile(asset('splash.html'));
  try {
    // the animation gets its two seconds even when the server is up at once
    [origin] = await Promise.all([startServer(), sleep(2000)]);
    await win.loadURL(origin + '/');
    win.on('close', confirmQuit);
  } catch (err) {
    if (!quitting) dialog.showErrorBox('Ariko Bot không khởi động được', err.message);
    app.quit();
  }
}

if (!app.requestSingleInstanceLock()) app.quit();
else {
  app.on('second-instance', () => { if (win) { if (win.isMinimized()) win.restore(); win.show(); win.focus(); } });
  app.on('window-all-closed', () => app.quit());
  app.on('will-quit', () => {
    quitting = true;
    // /T: the Python and ffmpeg processes the server started end with it
    if (server) try { execFileSync('taskkill', ['/PID', String(server.pid), '/T', '/F'], { windowsHide: true, stdio: 'ignore' }); } catch { /* already gone */ }
  });
  app.whenReady().then(main);
}

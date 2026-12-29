// The translation layer over the screen: see-through, on top, and every click goes to what is underneath.
const { BrowserWindow, globalShortcut, ipcMain, screen } = require('electron');

const HOTKEY = 'CommandOrControl+Shift+T'; // hide / show the layer while working in another program
const PAGE = `<!doctype html><meta charset="utf-8"><style>
html,body{margin:0;height:100%;overflow:hidden;background:transparent}
div{position:fixed;box-sizing:border-box;display:flex;align-items:center;color:#fff;border-radius:3px;padding:0 3px;font-family:'Segoe UI',sans-serif;line-height:1.15;overflow:hidden}
</style><body><script>
// text goes in as textContent: what was read from the screen is never treated as markup
function draw(boxes, style) {
  document.body.replaceChildren(...boxes.map(b => {
    const e = document.createElement('div');
    e.textContent = b.text;
    e.style.left = b.x * 100 + '%'; e.style.top = b.y * 100 + '%'; e.style.minWidth = b.w * 100 + '%'; e.style.minHeight = b.h * 100 + '%';
    e.style.maxWidth = (1 - b.x) * 100 + '%';
    e.style.fontSize = style.size ? style.size + 'px' : Math.max(12, Math.min(40, b.line * innerHeight * 0.75)) + 'px';
    e.style.background = 'rgba(0,0,0,' + style.opacity + ')';
    return e;
  }));
}
</script>`;

const number = (v, low, high) => Math.min(high, Math.max(low, Number(v) || 0));

module.exports = function overlay(ownSender, main) {
  let layer = null, ready = null, visible = true;
  const close = () => {
    layer?.destroy();
    layer = null;
    globalShortcut.unregister(HOTKEY);
  };
  const toggle = () => {
    visible = !visible;
    if (layer) visible ? layer.showInactive() : layer.hide();
    main()?.webContents.send('vt-overlay-visible', visible);
  };
  function open() {
    visible = true;
    layer = new BrowserWindow({
      ...screen.getPrimaryDisplay().bounds, frame: false, transparent: true, resizable: false, movable: false, focusable: false,
      skipTaskbar: true, hasShadow: false, show: false, webPreferences: { contextIsolation: true, sandbox: true, nodeIntegration: false },
    });
    layer.setIgnoreMouseEvents(true);            // clicks and the wheel pass through
    layer.setAlwaysOnTop(true, 'screen-saver');
    layer.setContentProtection(true);            // left out of screen capture, or we would read our own translation
    layer.on('closed', () => { layer = null; });
    ready = layer.loadURL('data:text/html;charset=utf-8,' + encodeURIComponent(PAGE)).then(() => layer?.showInactive());
    globalShortcut.register(HOTKEY, toggle);
  }
  ipcMain.on('vt-overlay', (event, boxes, style) => {
    if (!ownSender(event)) return;
    if (!Array.isArray(boxes)) return close();
    if (!layer) open();
    const clean = boxes.slice(0, 200).map(b => ({ text: String(b.text).slice(0, 1000), x: number(b.x, 0, 1), y: number(b.y, 0, 1), w: number(b.w, 0, 1), h: number(b.h, 0, 1), line: number(b.line, 0, 1) }));
    const look = { size: number(style?.size, 0, 80), opacity: number(style?.opacity ?? 0.8, 0.2, 1) };
    ready.then(() => layer?.webContents.executeJavaScript(`draw(${JSON.stringify(clean)}, ${JSON.stringify(look)})`)).catch(() => {});
  });
  return close;
};

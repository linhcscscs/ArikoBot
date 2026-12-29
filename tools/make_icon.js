// desktop/node_modules/electron/dist/electron.exe tools/make_icon.js — assets/icon.svg -> assets/icon.ico (run after editing the SVG).
const { app, BrowserWindow } = require('electron'), fs = require('fs'), path = require('path');
const assets = path.resolve(__dirname, '../assets');
const SIZES = [16, 24, 32, 48, 64, 128, 256];

app.whenReady().then(async () => {
  const win = new BrowserWindow({ show: false });
  await win.loadURL('about:blank');
  const svg = 'data:image/svg+xml;base64,' + fs.readFileSync(path.join(assets, 'icon.svg')).toString('base64');
  const urls = await win.webContents.executeJavaScript(`new Promise((ok, fail) => {
    const img = new Image();
    img.onerror = fail;
    img.onload = () => ok(${JSON.stringify(SIZES)}.map(n => {
      const c = document.createElement('canvas'); c.width = c.height = n;
      c.getContext('2d').drawImage(img, 0, 0, n, n);
      return c.toDataURL();
    }));
    img.src = ${JSON.stringify(svg)};
  })`);
  // .ico: header, one 16-byte entry per size, then the PNGs
  const pngs = urls.map(u => Buffer.from(u.split(',')[1], 'base64'));
  const head = Buffer.alloc(6 + 16 * pngs.length);
  head.writeUInt16LE(1, 2); head.writeUInt16LE(pngs.length, 4);
  let offset = head.length;
  pngs.forEach((png, i) => {
    const at = 6 + 16 * i;
    head.writeUInt8(SIZES[i] % 256, at); head.writeUInt8(SIZES[i] % 256, at + 1);
    head.writeUInt16LE(1, at + 4); head.writeUInt16LE(32, at + 6);
    head.writeUInt32LE(png.length, at + 8); head.writeUInt32LE(offset, at + 12);
    offset += png.length;
  });
  fs.writeFileSync(path.join(assets, 'icon.ico'), Buffer.concat([head, ...pngs]));
  if (process.env.ICON_PREVIEW) fs.writeFileSync(path.join(process.env.ICON_PREVIEW, 'preview.png'), pngs.at(-1));
  app.quit();
}).catch(e => { console.error(e); app.exit(1); });

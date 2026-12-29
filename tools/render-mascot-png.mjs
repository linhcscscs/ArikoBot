// Rebuilds the installer's mascot PNGs from assets/icon.svg using the machine's own headless Edge (same browser Compose.cs uses).
//   node tools/render-mascot-png.mjs   -> assets/mascot-idle.png, mascot-happy.png, mascot-error.png (256x256, transparent)
// The poses are string edits of the original artwork, so the SVG stays the single source of truth.
import { readFileSync, writeFileSync, rmSync, mkdtempSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const svg = readFileSync(join(root, 'assets', 'icon.svg'), 'utf8');
const findEdge = () => {
  for (const base of [process.env['ProgramFiles(x86)'], process.env.ProgramFiles, process.env.LOCALAPPDATA]) {
    const p = join(base ?? '', 'Microsoft', 'Edge', 'Application', 'msedge.exe');
    if (base && spawnSync(p, ['--version'], { timeout: 8000 }).status === 0) return p;
  }
  throw new Error('msedge.exe not found');
};
const edge = findEdge();
const work = mkdtempSync(join(tmpdir(), 'mascot-png-'));

const fire = (s, map) => Object.entries(map).reduce((t, [from, to]) => t.replaceAll(from, to), s);
// the horns share #ffd23f with the fire: lift the horn gradient out, cool the fire, put the horns back untouched (review P1-5)
const horn = svg.match(/<linearGradient id="horn"[\s\S]*?<\/linearGradient>/)?.[0];
const coolFire = s => {
  let e = horn ? s.replace(horn, '@@horn@@') : s;
  e = fire(e, { '#ff2e62': '#6d7a99', '#ff8a1f': '#8b97b3', '#ffd23f': '#aebacd', '#fff3b0': '#cfd8e8' });
  return horn ? e.replace('@@horn@@', horn) : e;
};
const poses = {
  idle: svg,
  // the eyes-happy layer (^ ^) ships inside the same artwork, hidden: just swap the two groups' opacity
  happy: svg.replace('<g class="eyes">', '<g class="eyes" opacity="0">').replace('<g class="eyes-happy" opacity="0">', '<g class="eyes-happy">'),
  // error: the fire ring cools to slate and the smile turns down (mascot.css .m-error keeps the same reading)
  error: coolFire(svg).replace(/<path class="mouth" d="[^"]*"/, '<path class="mouth" d="M119 175Q128 168.5 137 175"'),
};
try {
  for (const [name, src] of Object.entries(poses)) {
    const file = join(work, `${name}.svg`), out = join(root, 'assets', `mascot-${name}.png`);
    writeFileSync(file, src.replace('<svg ', '<svg style="background:none" '));
    // the scale factor is pinned: a machine on 125–200% display scaling would otherwise get 320px shots and fail the check
    const r = spawnSync(edge, ['--headless=new', '--disable-gpu', '--no-first-run', '--no-default-browser-check', '--hide-scrollbars',
      '--force-device-scale-factor=1', '--default-background-color=00000000', `--user-data-dir=${join(work, 'edge')}`, '--window-size=256,256', `--screenshot=${out}`, `file:///${file.replace(/\\/g, '/')}`], { timeout: 60000 });
    const png = readFileSync(out);
    const ok = png.subarray(1, 8).toString('latin1') === 'PNG\r\n\x1a\n' && png.readUInt32BE(16) === 256 && png.readUInt32BE(20) === 256 && png.length > 5000;
    if (!ok) { console.error(`${name}: bad screenshot (status ${r.status})`); process.exit(1); }
    console.log(`assets/mascot-${name}.png  ${png.length} bytes`);
  }
} finally { rmSync(work, { recursive: true, force: true }); }

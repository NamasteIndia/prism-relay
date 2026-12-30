// Takes the pictures in docs/screenshots/ for the README, the guides and the website, from the
// interface's own demo (made-up downloads, addresses and names; nothing from a real computer).
//
//   npm ci --prefix app && npm ci --prefix extension && npm run build --prefix extension
//   node scripts/screenshots.mjs [name…]      all of them, or only the ones named
//
// Needs Playwright with Chromium (`npm i -g playwright`, then NODE_PATH="$(npm root -g)").
import { spawn } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { dirname, extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const { chromium } = createRequire(import.meta.url)('playwright');
const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(root, 'docs', 'screenshots');
const { version } = JSON.parse(readFileSync(join(root, 'app', 'package.json'), 'utf8'));
const only = process.argv.slice(2);
const MB = 1024 * 1024;
const GB = 1024 * MB;

const MAIN = [1440, 900];
// Settings that show a feature in use.
const REGION = { proxy: { relayExclude: ['intranet.example.com'], relayRegion: 'frankfurt', relayRegions: [{ id: 'frankfurt', url: 'https://prism-relay-frankfurt.example.workers.dev/' }] } };
const SEEDING = { connection: { torrentSeeding: true, torrentSeedRatio: 2 } };
// name: [size of the window (src-tauri/src/windows.rs), demo address, options]
const APP = {
  'main-window': [MAIN, '/?theme=dark&ext=1&select=demo0&tab=connections#/'],
  'main-window-light': [MAIN, '/?theme=light&ext=1&select=demo0&tab=speed#/'],
  'details-window': [[760, 600], '/?theme=dark#/details/demo0', { wait: 6000 }],
  'settings-regions': [MAIN, '/?theme=dark&sheet=settings:proxy#/', { patch: REGION, scroll: 420 }],
  'details-relay': [[760, 600], '/?theme=dark#/details/demo21', { wait: 6000 }],
  'download-file-dialog': [[600, 440], '/?theme=dark#/capture/debian'],
  'video-dialog': [[680, 640], '/?theme=dark#/video/demo'],
  'complete-dialog': [[500, 300], '/?theme=dark#/complete/demo4'],
  'mini-window': [[360, 220], '/?theme=dark#/mini'],
  'model-window': [[760, 680], `/?theme=dark#/model/${Buffer.from('unsloth/Qwen3-8B-GGUF').toString('hex')}`],
  'onboarding-light': [[1280, 800], '/?theme=light&onboarding=1#/'],
  scheduler: [MAIN, '/?theme=dark&sheet=scheduler:night#/'],
  'settings-relay': [MAIN, '/?theme=dark&sheet=settings:proxy#/', { patch: REGION }],
  'settings-v2ray': [MAIN, '/?theme=dark&v2ray=1&tunnel=1&sheet=settings:v2ray#/'],
  'settings-torrents': [MAIN, '/?theme=dark&sharing=1&sheet=settings:torrents#/', { patch: SEEDING }],
  'settings-traffic': [MAIN, '/?theme=dark&sheet=settings:traffic#/'],
  'settings-usage': [MAIN, '/?theme=dark&sheet=settings:usage#/', { scroll: 330 }],
  'settings-appearance': [MAIN, '/?theme=light&sheet=settings:appearance#/'],
  'settings-browser-integration': [MAIN, '/?theme=dark&ext=1&sheet=settings:browser#/'],
};
const POPUP = {
  'extension-popup': { theme: 'dark' },
  'extension-popup-light': { theme: 'light' },
  'extension-sniffer': { theme: 'dark', view: 'sniffer' },
};

const wanted = (name) => !only.length || only.includes(name);

/** WebP straight from Chromium: a tenth of a PNG's size at twice the pixels. */
async function shoot(page, name) {
  // A settings page: its sheet without the blurred window around it.
  const box = await (await page.$('.modal--sheet'))?.boundingBox();
  const clip = box && { ...box, scale: 1 };
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } });
  const { data } = await cdp.send('Page.captureScreenshot', { format: 'webp', quality: 90, ...(clip && { clip }) });
  writeFileSync(join(out, `${name}.webp`), Buffer.from(data, 'base64'));
  console.log(name);
}

/** The extension's background as the popup sees it: answers with made-up downloads and media. */
function fakeChrome({ version, theme, MB, GB }) {
  localStorage.setItem('theme', theme);
  const wave = (top) => Array.from({ length: 60 }, (_, i) => top * (0.72 + 0.2 * Math.sin(i / 6) + 0.06 * Math.sin(i * 1.7)) * MB);
  const row = (downloadId, name, status, downloaded, size, speed) => ({
    downloadId, name, status, downloaded, size, speed, percent: (downloaded / size) * 100, etaSeconds: speed ? (size - downloaded) / speed : null,
  });
  const media = (key, name, kind, more) => ({ key, url: `https://media.example.com/${name}`, name, kind, streamKind: 'muxed', ts: Date.now(), ...more });
  const connection = { state: 'connected', appVersion: version, checkedAt: Date.now() };
  const answers = {
    version: { version },
    refreshStatus: connection,
    popupState: {
      connection,
      state: { paused: false, settings: { captureEnabled: true, captureAll: false, captureMagnets: true, minSize: 0, excludedSites: [], bypassKey: 'alt', showVideoButton: true } },
      media: [
        media('a', 'spring-open-movie.m3u8', 'hls', { quality: '2160p' }),
        media('b', 'behind-the-scenes.mp4', 'file', { mime: 'video/mp4', quality: '1080p', size: 148 * MB }),
        media('c', 'soundtrack.mp3', 'audio', { mime: 'audio/mpeg', size: 8.4 * MB }),
      ],
      tabUrl: 'https://media.example.com/',
    },
    pageImages: [
      { url: `${location.origin}/pictures/mountain-lake.jpg`, width: 3840, height: 2160, alt: 'Mountain lake' },
      { url: `${location.origin}/pictures/evening-ridge.webp`, width: 1920, height: 1080, alt: 'Evening ridge' },
    ],
    downloads: {
      ok: true, active: 3, total: 24, counts: { active: 5, failed: 1, completed: 18 }, downloadSpeed: 38.6 * MB, uploadSpeed: 1.2 * MB,
      speeds: { download: wave(40), upload: wave(1.4) },
      relay: { state: 'ok', host: 'relay.example.workers.dev', pingMs: 48, pings: [52, 48, 61, 47, 55, 49, 72, 46, 51, 47, 50, 48], ip: '203.0.113.24', colo: 'FRA', city: 'Frankfurt', country: 'DE', cloudflare: 'none' },
      downloads: [
        row('1', 'ubuntu-26.04-desktop-amd64.iso', 'downloading', 3.9 * GB, 6.2 * GB, 23.1 * MB),
        row('2', 'Cosmos Laundromat (4K HDR).mkv', 'downloading', 0.6 * GB, 3.4 * GB, 9.2 * MB),
        row('3', 'debian-13.1.0-amd64-netinst.iso', 'downloading', 626 * MB, 754 * MB, 6.3 * MB),
        row('4', 'photos-2026-summer.zip', 'paused', 0.9 * GB, 2.1 * GB, 0),
      ],
    },
  };
  const event = { addListener() {}, removeListener() {} };
  window.chrome = {
    runtime: { sendMessage: async (m) => answers[m.kind] ?? { ok: true }, onMessage: event, getManifest: () => ({ version }), getURL: (p) => p, reload() {} },
    i18n: { getMessage: () => '', getUILanguage: () => 'en' },
    storage: { local: { get: async () => ({}), set: async () => {} }, onChanged: event },
    tabs: { query: async () => [{ id: 1 }], onUpdated: event, onActivated: event },
  };
}

mkdirSync(out, { recursive: true });
const PORT = 5197;
const vite = spawn(process.execPath, [join(root, 'app/node_modules/vite/bin/vite.js'), '--port', String(PORT)], { cwd: join(root, 'app'), stdio: 'ignore' });
const popupDir = join(root, 'extension', 'build', 'chromium');
const TYPES = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.svg': 'image/svg+xml', '.png': 'image/png', '.woff2': 'font/woff2' };
const picture = (a, b) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><defs><linearGradient id="g" x2="1" y2="1"><stop stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs><rect width="64" height="64" fill="url(#g)"/><circle cx="44" cy="20" r="8" fill="#fff" fill-opacity=".7"/><path d="M0 52 22 30l16 16 10-8 16 14v12H0z" fill="#000" fill-opacity=".3"/></svg>`;
const files = createServer((req, res) => {
  try {
    const path = new URL(req.url, 'http://localhost').pathname;
    if (path.startsWith('/pictures/')) {
      res.writeHead(200, { 'Content-Type': 'image/svg+xml' }).end(path.includes('lake') ? picture('#3fb8ff', '#7c6cff') : picture('#ff8a5e', '#c23b8a'));
      return;
    }
    const body = readFileSync(join(popupDir, path));
    res.writeHead(200, { 'Content-Type': TYPES[extname(path)] ?? 'application/octet-stream' }).end(body);
  } catch {
    res.writeHead(404).end();
  }
}).listen(0);

const browser = await chromium.launch();
try {
  for (let i = 0; ; i++) {
    if (await fetch(`http://localhost:${PORT}/`).then((r) => r.ok, () => false)) break;
    if (i > 100) throw new Error('the demo did not start');
    await new Promise((r) => setTimeout(r, 200));
  }
  const open = async ([width, height], colorScheme) => {
    const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 2, colorScheme, locale: 'en-US' });
    return context.newPage();
  };
  const jobs = [];
  for (const [name, [size, address, { wait = 3000, patch, scroll } = {}]] of Object.entries(APP)) {
    jobs.push([name, async () => {
      const page = await open(size, address.includes('theme=light') ? 'light' : 'dark');
      await page.goto(`http://localhost:${PORT}${address}`);
      if (patch) await page.evaluate(async (patch) => (await import('/src/lib/mock.ts')).invoke('update_settings', { patch }), patch);
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(wait);
      if (scroll) {
        await page.mouse.move(size[0] / 2 + 150, size[1] / 2);
        await page.mouse.wheel(0, scroll);
        await page.mouse.move(0, 0);
        await page.waitForTimeout(800);
      }
      return page;
    }]);
  }
  for (const [name, { theme, view }] of Object.entries(POPUP)) {
    jobs.push([name, async () => {
      const page = await open([400, 600], theme);
      await page.addInitScript(fakeChrome, { version, theme, MB, GB });
      await page.goto(`http://localhost:${files.address().port}/popup.html?tabId=1`);
      if (view) await page.click(`.tabs [data-id="${view}"]`);
      await page.waitForTimeout(2500);
      return page;
    }]);
  }
  const queue = jobs.filter(([name]) => wanted(name));
  await Promise.all(
    Array.from({ length: 4 }, async () => {
      for (let job; (job = queue.shift()); ) {
        const page = await job[1]();
        await shoot(page, job[0]);
        await page.context().close();
      }
    }),
  );
} finally {
  await browser.close();
  files.close();
  vite.kill();
}

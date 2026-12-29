// The browser extension with the installed app on Windows: downloads must show on the toolbar icon
// and in the popup, whichever of the two was started first. Run it on a throwaway machine.
//   node extension/e2e/installed-app.mjs <Prism-Relay_*_x64-setup.exe> <dir for screenshots> [extension folder]
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { chromium } from 'playwright';

const [setup, out, givenExtension] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const tmp = mkdtempSync(join(tmpdir(), 'prism-progress-'));
const data = join(tmp, 'data');
const env = { ...process.env, PRISM_DATA_DIR: data };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(what, ms, fn) {
  const from = Date.now();
  for (;;) {
    const v = await fn().catch(() => null);
    if (v) return { v, took: Date.now() - from };
    if (Date.now() - from > ms) return null;
    await sleep(100);
  }
}
const results = [];
function check(what, r, detail = (v) => v) {
  results.push(!!r);
  console.log(r ? `  ✔ ${what} (${r.took} ms): ${JSON.stringify(detail(r.v))}` : `  ✘ ${what}`);
}

execFileSync(resolve(setup), ['/S']);
const folder = join(process.env.LOCALAPPDATA, 'Prism');
const host = join(folder, 'prism-native-host.exe');
let app;
// The first start of a new program can take a while on a busy machine; one that hangs never ends.
const startApp = async (dir = data) => {
  app = spawn(join(folder, 'prism-relay.exe'), ['--background'], { env: { ...env, PRISM_DATA_DIR: dir }, stdio: 'ignore' });
  const r = await until('the app', 120_000, async () => existsSync(join(dir, 'ipc.json')));
  if (r) return r.took;
  // Why not: how it ended (3221225725 is a stack overflow), and what it wrote down.
  console.log('exit code:', app.exitCode, 'files:', existsSync(dir) && readdirSync(dir));
  const logs = join(dir, 'logs');
  for (const f of existsSync(logs) ? readdirSync(logs) : []) console.log(readFileSync(join(logs, f), 'utf8').slice(-6000));
  assert.fail('the app did not start');
};
const stopApp = async () => {
  try {
    execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' });
  } catch {
    /* it is gone */
  }
  await sleep(1500);
};
const cli = (...args) => execFileSync(host, args, { env, encoding: 'utf8' });
const add = (name) => cli('add', `http://127.0.0.1:8099/${name}?size=400000000`, '--folder', join(data, 'files'));

// The first start creates the database.
console.log('first start:', await startApp(), 'ms');
await sleep(5000);
await stopApp();
const starts = [];
for (let i = 0; i < 12; i++) {
  starts.push(await startApp(join(tmp, `start-${i}`)));
  await stopApp();
}
console.log('starts with an empty folder (ms):', starts.join(', '));
const db = new DatabaseSync(join(data, 'prism.db'));
db.prepare('INSERT OR REPLACE INTO settings(key,value) VALUES(?,?)').run(
  'settings',
  JSON.stringify({
    automation: { enabled: true },
    onboardingDone: true,
    lastSeenVersion: '999.0.0',
    general: { checkUpdates: false, showProgressWindow: false, showCompletionDialog: false, notifications: false, language: 'en' },
    video: { autoUpdate: false },
  }),
);
db.close();

cli("register", "--browsers", "chromium", "--manifest-dir", join(tmp, "nm"));
const nm = execFileSync('reg', ['query', 'HKCU\\Software\\Chromium\\NativeMessagingHosts\\dev.prism.host', '/ve'], { encoding: 'utf8' });
const nmFile = /REG_SZ\s+(.*)/.exec(nm)[1].trim();
for (const key of ['Google\\Chrome', 'Google\\Chrome for Testing']) execFileSync('reg', ['add', `HKCU\\Software\\${key}\\NativeMessagingHosts\\dev.prism.host`, '/ve', '/d', nmFile, '/f']);

const extension = join(tmp, 'extension');
cpSync(givenExtension ?? join(folder, 'extension', 'chromium'), extension, { recursive: true });
const server = spawn(process.execPath, [resolve('scripts/usage-server.mjs')], { stdio: 'ignore' });
let context;
try {
  context = await chromium.launchPersistentContext(join(tmp, 'profile'), {
    channel: 'chromium',
    headless: true,
    deviceScaleFactor: 2,
    args: [`--disable-extensions-except=${extension}`, `--load-extension=${extension}`],
    env,
  });
  const worker = async () => context.serviceWorkers().find((w) => w.url().endsWith('/background.js')) ?? context.waitForEvent('serviceworker', { timeout: 15_000 });
  const badge = async () => (await worker()).evaluate(async () => ({ text: await chrome.action.getBadgeText({}), title: await chrome.action.getTitle({}) }));
  const progress = async () => {
    const b = await badge();
    return /Downloading/.test(b.title) && b.text === '1' && b;
  };
  // Without developer mode the browser turns an unpacked extension off when it reloads. Set on the
  // extensions page: Windows discards a value written into the profile's preferences by anyone else.
  const extensions = await context.newPage();
  await extensions.goto('chrome://extensions');
  const developerMode = () => extensions.evaluate(async () => (await chrome.developerPrivate.getProfileConfiguration()).inDeveloperMode);
  await extensions.evaluate(() => chrome.developerPrivate.updateProfileConfiguration({ inDeveloperMode: true }));
  console.log('developer mode:', await developerMode());
  await sleep(4000);
  console.log('version', await (await worker()).evaluate(() => chrome.runtime.getManifest().version), 'app closed:', JSON.stringify(await badge()));

  // 1. The app is opened after the browser, and a download is started in it.
  await startApp();
  cli('limit', '4M');
  add('first.bin');
  check('the icon shows a download when the app was opened after the browser', await until('badge', 12_000, progress));

  // 2. The popup.
  const id = new URL((await worker()).url()).host;
  const popup = await context.newPage();
  await popup.setViewportSize({ width: 400, height: 600 });
  await popup.goto(`chrome-extension://${id}/popup.html`);
  const row = async () => {
    const at = await popup.locator('.dl .meta').first().textContent({ timeout: 500 });
    return /\/s/.test(at) && { at, bar: await popup.locator('.dl .bar > span').first().getAttribute('style'), height: (await popup.locator('.dl').first().boundingBox())?.height };
  };
  check('the popup shows the download', await until('popup', 15_000, row));
  check('the tiles show it too', await until('tiles', 5000, async () => {
    const [down, active] = [await popup.locator('#down').textContent(), await popup.locator('#active').textContent()];
    return !/^0/.test(down) && active === '1' && { down, active };
  }));
  await popup.screenshot({ path: join(out, 'popup.png') });
  await popup.click('.tabs [data-id="sniffer"]');
  await popup.screenshot({ path: join(out, 'popup-sniffer.png') });
  await popup.click('.tabs [data-id="tasks"]');
  const settings = await context.newPage();
  await settings.goto(`chrome-extension://${id}/options.html#integration`);
  check('the settings page knows the app', await until('settings', 5000, async () => (await settings.locator('#badge.ok').count()) === 1 && (await settings.locator('#versions').textContent())));
  await settings.screenshot({ path: join(out, 'settings.png') });
  await settings.close();
  const first = await badge();
  check('its tooltip follows the download', await until('moves', 20_000, async () => (await badge()).title !== first.title && [first.title, (await badge()).title]));

  // 3. Paused: nothing downloads. Then a second one, with both running all along.
  cli('pause', '--all');
  check('the icon is empty again', await until('empty', 10_000, async () => (await badge()).text === '' && 'empty'));
  // Removed in the popup: off the list, once the click is confirmed.
  const remove = popup.locator('.dl [data-do="remove"]').first();
  await remove.click();
  const asked = await popup.locator('.dl').count();
  await remove.click();
  check('remove asks once, then takes it off the list', asked === 1 && await until('removed', 10_000, async () => (await popup.locator('.dl').count()) === 0 && 'removed'));
  await sleep(3000);
  add('second.bin');
  check('the icon shows a download when both were running', await until('badge', 12_000, progress));

  // 4. The app is closed and opened again.
  await stopApp();
  check('closed', await until('gone', 10_000, async () => !(await progress()) && (await badge())));
  await startApp();
  add('third.bin');
  check('the icon shows a download after the app was opened again', await until('badge', 12_000, progress));

  // 5. An update puts new files in the folder: the extension reloads itself (it looks once a minute).
  const { version } = JSON.parse(readFileSync(join(extension, 'manifest.json'), 'utf8'));
  for (const file of ['background.js', 'popup.js', 'manifest.json']) {
    const path = join(extension, file);
    writeFileSync(path, readFileSync(path, 'utf8').replaceAll(`"${version}"`, `"${version}.1"`));
  }
  const running = async () => {
    const page = await context.newPage();
    try {
      await page.goto(`chrome-extension://${id}/options.html`);
      return await page.evaluate(async () => (await chrome.runtime.sendMessage({ kind: 'version' }))?.version);
    } finally {
      await page.close();
    }
  };
  // Only the browser's own page is open meanwhile, so this is the background's own doing.
  await popup.close();
  const reloaded = context.waitForEvent('serviceworker', { timeout: 80_000 }).then(() => true, () => false);
  check('the extension reloads itself after an update', (await reloaded) && (await until('version', 10_000, async () => (await running()) === `${version}.1` && `${version}.1`)));
  const infos = await extensions.evaluate(async () => (await chrome.developerPrivate.getExtensionsInfo()).map((x) => [x.version, x.state, JSON.stringify(x.disableReasons)].join(' ')));
  console.log('the browser has:', infos.join('; '), '· developer mode:', await developerMode());
} finally {
  await context?.close().catch(() => undefined);
  await stopApp();
  server.kill();
  if (existsSync(join(data, 'logs'))) cpSync(join(data, 'logs'), join(out, 'logs'), { recursive: true });
  writeFileSync(join(out, 'manifest.json'), readFileSync(join(extension, 'manifest.json')));
}
process.exit(results.every(Boolean) ? 0 : 1);

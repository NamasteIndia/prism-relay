import { localizeDocument, t } from '../shared/i18n';
import { api, sendInternal } from '../shared/api';
import { icons, prismMark } from '../shared/icons';
import type { ActionResult, ConnectionInfo } from '../shared/messages';
import type { CaptureSettings } from '../shared/protocol';
import { DEFAULT_SETTINGS, STATE_KEY, type StoredState, normalizeState } from '../shared/settings';
import { reloadIfBehind } from '../shared/refresh';
import { type Theme, applyTheme, getTheme, setTheme } from '../shared/theme';

applyTheme();
localizeDocument();

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const form = $<HTMLFormElement>('form');

$('mark').innerHTML = prismMark(40);
$('computer').innerHTML = icons.computer(22);
for (const [id, icon, label] of [['website', icons.globe(18), t('website')], ['source', icons.code(18), t('sourceCode')]] as const) {
  $(id).innerHTML = icon;
  $(id).title = label;
  $(id).setAttribute('aria-label', label);
}

function setStatus(text: string, kind: '' | 'ok' | 'bad' = '', where = 'status'): void {
  const status = $(where);
  status.textContent = text;
  status.className = `muted small ${kind}`;
}

function fill(s: CaptureSettings, st?: StoredState): void {
  $<HTMLInputElement>('captureEnabled').checked = s.captureEnabled;
  $<HTMLInputElement>('captureAll').checked = s.captureAll;
  $<HTMLInputElement>('captureMagnets').checked = s.captureMagnets;
  $<HTMLInputElement>('showVideoButton').checked = s.showVideoButton;
  $<HTMLInputElement>('compactVideoButton').checked = s.videoButtonStyle === 'compact';
  $<HTMLSelectElement>('bypassKey').value = s.bypassKey;
  $<HTMLTextAreaElement>('extensions').value = s.extensions.join(' ');
  $<HTMLTextAreaElement>('mimeTypes').value = s.mimeTypes.join('\n');
  $<HTMLInputElement>('minSize').value = String(Math.round(s.minSize / 1024));
  $<HTMLTextAreaElement>('excludedSites').value = s.excludedSites.join('\n');
  $<HTMLTextAreaElement>('videoSites').value = s.videoSites.join('\n');
  if (st) {
    $('source-line').textContent =
      st.settingsSource === 'app'
        ? t('localOverridesApp', st.appVersion ? ` (v${st.appVersion})` : '')
        : t('usingLocalSettings');
  }
}

function read(): Partial<CaptureSettings> {
  const lines = (id: string) => $<HTMLTextAreaElement>(id).value.split(/\n+/).map((s) => s.trim()).filter(Boolean);
  return {
    captureEnabled: $<HTMLInputElement>('captureEnabled').checked,
    captureAll: $<HTMLInputElement>('captureAll').checked,
    captureMagnets: $<HTMLInputElement>('captureMagnets').checked,
    showVideoButton: $<HTMLInputElement>('showVideoButton').checked,
    videoButtonStyle: $<HTMLInputElement>('compactVideoButton').checked ? 'compact' : 'full',
    bypassKey: $<HTMLSelectElement>('bypassKey').value as CaptureSettings['bypassKey'],
    extensions: $<HTMLTextAreaElement>('extensions').value.split(/[\s,;]+/).filter(Boolean),
    mimeTypes: lines('mimeTypes'),
    minSize: Math.max(0, Number($<HTMLInputElement>('minSize').value) || 0) * 1024,
    excludedSites: lines('excludedSites'),
    videoSites: lines('videoSites'),
  };
}

async function load(): Promise<void> {
  const r = await api.storage.local.get(STATE_KEY);
  const st = normalizeState(r[STATE_KEY]);
  fill(st.settings, st);
}

async function save(): Promise<void> {
  const r = await sendInternal<{ ok: boolean; state?: StoredState; error?: string }>({ kind: 'saveSettings', settings: read() });
  if (r?.ok && r.state) {
    fill(r.state.settings, r.state);
    setStatus(t('saved'), 'ok');
  } else setStatus(r?.error ?? t('couldNotSave'), 'bad');
}

form.addEventListener('submit', (e) => {
  e.preventDefault();
  void save();
});
// A switch does what it says at once: one left unsaved went on capturing.
form.addEventListener('change', (e) => {
  if (e.target instanceof HTMLInputElement && e.target.type === 'checkbox') void save();
});

$('reset').addEventListener('click', () => {
  fill(DEFAULT_SETTINGS);
  setStatus(t('defaultsRestored'));
});

$('sync').addEventListener('click', async () => {
  setStatus(t('askingPrism'), '', 'sync-status');
  const r = await sendInternal<{ ok: boolean; state?: StoredState; error?: string }>({ kind: 'syncSettings' });
  if (r?.ok && r.state) {
    fill(r.state.settings, r.state);
    setStatus(t('settingsSynced'), 'ok', 'sync-status');
  } else setStatus(t('syncFailed', r?.error ?? t('noAnswer')), 'bad', 'sync-status');
});

// ---- tabs ----------------------------------------------------------------------

const TABS = ['general', 'appearance', 'integration', 'help'];

function showTab(id: string): void {
  for (const name of TABS) {
    const on = name === id;
    $(`panel-${name}`).hidden = !on;
    $(`tab-${name}`).setAttribute('aria-selected', String(on));
    $(`tab-${name}`).tabIndex = on ? 0 : -1;
  }
  // General and Appearance share the form and its Save button.
  form.hidden = id !== 'general' && id !== 'appearance';
}

function pick(id: string): void {
  history.replaceState(null, '', `#${id}`);
  showTab(id);
}

const fromHash = () => showTab(TABS.find((name) => location.hash === `#${name}`) ?? 'general');
$('tabs').addEventListener('click', (e) => {
  const id = (e.target as HTMLElement).closest('button')?.id.slice('tab-'.length);
  if (id) pick(id);
});
$('tabs').addEventListener('keydown', (e) => {
  const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
  const now = TABS.findIndex((name) => !$(`panel-${name}`).hidden);
  if (!step) return;
  const next = TABS[(now + step + TABS.length) % TABS.length]!;
  pick(next);
  $(`tab-${next}`).focus();
});
window.addEventListener('hashchange', fromHash);
fromHash();

// ---- theme ---------------------------------------------------------------------

function showTheme(): void {
  for (const b of document.querySelectorAll<HTMLElement>('[data-theme-choice]')) b.setAttribute('aria-pressed', String(b.dataset.themeChoice === getTheme()));
}
$('theme').addEventListener('click', (e) => {
  const choice = (e.target as HTMLElement).dataset.themeChoice;
  if (choice) setTheme(choice as Theme);
  showTheme();
});
showTheme();

// ---- the app on this computer --------------------------------------------------------

function showConnection(c: ConnectionInfo | undefined): void {
  const own = api.runtime.getManifest().version;
  const ok = c?.state === 'connected';
  const bad = !!c && !ok && c.state !== 'unknown';
  const badge = $('badge');
  badge.className = `chip ${ok ? 'ok' : bad ? 'bad' : 'unknown'}`;
  badge.innerHTML = '<span class="dot"></span>';
  badge.append(t(ok ? 'connected' : bad ? 'notConnected' : 'checking'));
  $('versions').textContent = t('versions', [c?.appVersion ?? '–', own]);
  $('connection').className = `backend ${ok ? 'ok' : bad ? 'bad' : ''}`;
  $('connection-icon').innerHTML = bad ? icons.alert(22) : icons.shield(22);
  $('connection-title').textContent = ok ? t('connectionReady') : c?.state === 'host_missing' ? t('integrationMissing') : bad ? t('prismUnreachable') : t('checking');
  $('connection-hint').textContent = ok
    ? c.appVersion && c.appVersion !== own ? t('versionsDiffer') : ''
    : c?.state === 'host_missing' ? t('repairHint') : bad ? t('startOrRepairHint') : '';
  // Without the integration there is no way to ask the app for anything.
  for (const id of ['open-app', 'repair']) $<HTMLButtonElement>(id).disabled = c?.state === 'host_missing';
}

async function check(): Promise<void> {
  showConnection(undefined);
  showConnection(await sendInternal<ConnectionInfo>({ kind: 'refreshStatus' }));
}

$('check').addEventListener('click', () => void check());
for (const [id, page] of [['open-app', 'main'], ['repair', 'browserIntegration']] as const) {
  $(id).addEventListener('click', async () => {
    await sendInternal<ActionResult>({ kind: 'openApp', page });
    await check();
  });
}

void check();
void load();
void sendInternal<{ version?: string }>({ kind: 'version' }).then((r) => r && reloadIfBehind(r.version));

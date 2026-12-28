import { setDocumentLanguage, t } from '../shared/i18n';
import { api, sendInternal } from '../shared/api';
import { icons, prismMark } from '../shared/icons';
import { type MediaItem, type StreamFamily, groupStreams, humanSize, variantLabel } from '../shared/media';
import type { ActionResult, ConnectionInfo, PopupState } from '../shared/messages';
import { type DownloadAction, downloadAction, sameRows, shortTime } from '../shared/downloads';
import type { BatchKind, DownloadsReply, PopupDownload } from '../shared/protocol';

setDocumentLanguage();

const app = document.getElementById('app')!;
let tabId = -1;
let state: PopupState | null = null;
let busy = false;
/** The rendition picked in each stream's row (by family key); the best one otherwise. */
const chosen = new Map<string, string>();
/** The app's downloads; `null` while they aren't known (it isn't running, or is an older one). */
let downloads: DownloadsReply | null = null;
/** What is typed into the link field, kept while the popup is drawn again. */
let link = '';

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);
}

function toast(text: string, bad = false): void {
  let t = document.querySelector<HTMLDivElement>('.toast');
  if (!t) {
    t = document.createElement('div');
    t.className = 'toast glass';
    t.setAttribute('role', 'status');
    document.body.append(t);
  }
  t.textContent = text;
  t.classList.toggle('bad', bad);
  t.classList.add('show');
  clearTimeout(Number(t.dataset.timer));
  t.dataset.timer = String(setTimeout(() => t!.classList.remove('show'), 2200));
}

function chip(c: ConnectionInfo): string {
  if (c.state === 'connected') return `<span class="chip ok" id="conn" data-state="connected"><span class="dot"></span>${t('connected')}${c.appVersion ? ` · v${esc(c.appVersion)}` : ''}</span>`;
  if (c.state === 'unknown') return `<span class="chip unknown" id="conn" data-state="unknown"><span class="dot"></span>${t('checking')}</span>`;
  return `<span class="chip bad" id="conn" data-state="${c.state}"><span class="dot"></span>${t('notConnected')}</span>`;
}

function alertCard(c: ConnectionInfo): string {
  if (c.state === 'connected' || c.state === 'unknown') return '';
  const missing = c.state === 'host_missing';
  const title = missing ? t('integrationMissing') : t('prismUnreachable');
  const hint = missing
    ? t('repairHint')
    : t('startOrRepairHint');
  return `<section class="alert glass" id="fix">
    <span class="ic">${icons.alert(18)}</span><b>${title}</b>
    <p>${hint}${c.error ? `<br><span class="small">${esc(t('details', c.error))}</span>` : ''}</p>
    <div class="actions">
      ${missing ? '' : `<button class="btn primary" data-act="launch">${icons.external(14)}${t('startPrism')}</button>`}
      <button class="btn" data-act="retry">${icons.refresh(14)}${t('retry')}</button>
    </div>
  </section>`;
}

function kindIcon(m: MediaItem): string {
  if (m.kind === 'audio') return icons.audio(16);
  if (m.kind === 'hls' || m.kind === 'dash') return icons.stream(16);
  return icons.film(16);
}

function mediaMeta(m: MediaItem, picker = false): string {
  const kind = m.kind === 'hls' ? 'HLS' : m.kind === 'dash' ? 'DASH' : m.mime || (m.kind === 'audio' ? t('audio') : t('video'));
  // With a quality picker next to it, the picker says the quality and size.
  return picker ? kind : [kind, m.quality, humanSize(m.size)].filter(Boolean).join(' · ');
}

function chosenOf(g: StreamFamily): MediaItem {
  return g.ordered.find((m) => m.key === chosen.get(g.key)) ?? g.primary;
}

/** One row per stream (#230); a stream seen in several qualities gets a picker. */
function mediaRow(g: StreamFamily): string {
  const m = chosenOf(g);
  const picker =
    g.ordered.length > 1
      ? `<select class="variant" data-fam="${esc(g.key)}" aria-label="${esc(t('quality'))}" title="${esc(t('quality'))}">${g.ordered
          .map((v) => `<option value="${esc(v.key)}"${v === m ? ' selected' : ''}>${esc([variantLabel(v), humanSize(v.size)].filter(Boolean).join(' · '))}</option>`)
          .join('')}</select>`
      : '';
  return `<div class="media" data-key="${esc(m.key)}">
    <span class="kind">${kindIcon(m)}</span>
    <span class="tx"><span class="name" title="${esc(m.url)}">${esc(m.name)}</span><span class="meta${picker ? ' has-variant' : ''}"><span>${esc(mediaMeta(m, !!picker))}</span>${picker}</span></span>
    <button class="btn" data-act="media" data-key="${esc(m.key)}">${icons.download(14)}${t('download')}</button>
  </div>`;
}

function mediaSection(media: MediaItem[]): string {
  const groups = groupStreams(media);
  return `<h2>${t('mediaOnPage')} <span class="count" id="media-count">${groups.length}</span>${
    groups.length ? `<span class="spacer"></span><button class="btn ghost small" data-act="clear" title="${esc(t('clearMediaHint'))}">${t('clearMedia')}</button>` : ''
  }</h2>
      <div class="list" id="media">${
        groups.length ? groups.map(mediaRow).join('') : `<div class="empty"><b>${t('noMedia')}</b>${t('playMediaHint')}</div>`
      }</div>`;
}

const STATUS_TEXT: Record<string, () => string> = {
  idle: () => t('statusStopped'),
  queued: () => t('statusQueued'),
  connecting: () => t('statusConnecting'),
  retrying: () => t('statusRetrying'),
  paused: () => t('statusPaused'),
  processing: () => t('statusFinishing'),
  completed: () => t('statusCompleted'),
  failed: () => t('statusFailed'),
};

function downloadMeta(d: PopupDownload): string {
  const size = humanSize(d.size ?? undefined);
  if (d.status === 'completed') return [t('statusCompleted'), size].filter(Boolean).join(' · ');
  const done = humanSize(d.downloaded);
  const amount = size ? `${done || '0 B'} / ${size}` : done;
  if (d.status !== 'downloading') return [STATUS_TEXT[d.status]?.() ?? '', amount].filter(Boolean).join(' · ');
  return [d.speed ? `${humanSize(d.speed)}/s` : '', amount, d.etaSeconds ? shortTime(d.etaSeconds) : ''].filter(Boolean).join(' · ');
}

function downloadRow(d: PopupDownload): string {
  const action = downloadAction(d.status);
  const label = action === 'pause' ? t('pause') : t('resume');
  return `<div class="dl" data-id="${esc(d.downloadId)}" data-status="${esc(d.status)}">
    <span class="tx"><span class="name" title="${esc(d.name)}">${esc(d.name)}</span>
      <span class="bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-label="${esc(d.name)}"><span></span></span>
      <span class="meta"></span></span>
    ${
      action
        ? `<button class="btn ghost icon" data-act="control" data-id="${esc(d.downloadId)}" data-do="${action}" title="${label}" aria-label="${label}: ${esc(d.name)}">${action === 'pause' ? icons.pause(16) : icons.play(16)}</button>`
        : ''
    }
  </div>`;
}

function downloadsSection(): string {
  if (!downloads) return '';
  const { active, total, downloads: list } = downloads;
  return `<h2>${t('downloads')} <span class="count" id="dl-count">${active || total}</span></h2>
    <div class="list" id="downloads">${list.length ? list.map(downloadRow).join('') : `<div class="empty">${t('noDownloads')}</div>`}</div>`;
}

/** The numbers only: the buttons stay as they are, so focus and clicks survive the updates. */
function fillDownloads(): void {
  for (const d of downloads?.downloads ?? []) {
    const row = document.querySelector<HTMLElement>(`.dl[data-id="${CSS.escape(d.downloadId)}"]`);
    if (!row) continue;
    row.querySelector('.meta')!.textContent = downloadMeta(d);
    const bar = row.querySelector<HTMLElement>('.bar')!;
    bar.hidden = d.status === 'completed';
    bar.firstElementChild!.setAttribute('style', `width:${Math.min(100, Math.max(0, d.percent ?? 0))}%`);
    if (d.percent != null) bar.setAttribute('aria-valuenow', String(Math.round(d.percent)));
  }
}

async function followDownloads(): Promise<void> {
  if (state?.connection.state === 'connected') {
    const r = await sendInternal<DownloadsReply | ActionResult>({ kind: 'downloads' });
    const next = r?.ok && 'downloads' in r ? r : null;
    // An app from before this list refuses the question: no reason to go on asking.
    const old = !!r && !r.ok && (r as { code?: string }).code === 'bad_request';
    const same = !!next && !!downloads && sameRows(downloads.downloads, next.downloads);
    downloads = next;
    const section = document.getElementById('dl-section');
    if (section) {
      if (!same) section.innerHTML = downloadsSection();
      section.hidden = !downloads;
      const count = document.getElementById('dl-count');
      if (count && next) count.textContent = String(next.active || next.total);
      fillDownloads();
    }
    if (old) return;
  }
  setTimeout(() => void followDownloads(), 1000);
}

function render(): void {
  if (!state) return;
  const typing = document.activeElement?.id === 'link';
  const { connection, media, state: st } = state;
  const capturing = st.settings.captureEnabled && !st.paused;
  app.innerHTML = `
    <header class="top">
      <span class="tile">${prismMark(24)}</span>
      <div class="brand"><b>Prism Relay</b><span class="muted">${t('downloadManager')}</span></div>
      ${chip(connection)}
    </header>
    ${alertCard(connection)}
    <section class="row glass">
      <div class="tx"><b>${t('captureDownloads')}</b><span>${
        !st.settings.captureEnabled ? t('disabledInSettings') : st.paused ? t('capturePaused') : st.settings.captureAll ? t('allOpenInPrism') : t('matchingOpenInPrism')
      }</span></div>
      <label class="switch" title="${t('pauseCapture')}"><input type="checkbox" id="capture" ${capturing ? 'checked' : ''} ${
        st.settings.captureEnabled ? '' : 'disabled'
      } aria-label="${t('captureDownloads')}"><span></span></label>
    </section>
    <section class="paste glass">
      <input id="link" type="text" spellcheck="false" autocomplete="off" placeholder="${esc(t('pasteLink'))}" aria-label="${esc(t('pasteLink'))}" value="${esc(link)}">
      <button class="btn" data-act="add">${icons.download(14)}${t('download')}</button>
    </section>
    <section class="section glass" id="dl-section" ${downloads ? '' : 'hidden'}>${downloadsSection()}</section>
    <section class="section glass" id="media-section">${mediaSection(media)}</section>
    <section class="grab">
      <button class="btn" data-act="collect" data-mode="links">${icons.link(18)}${t('allLinks')}</button>
      <button class="btn" data-act="collect" data-mode="images">${icons.image(18)}${t('allImages')}</button>
      <button class="btn" data-act="collect" data-mode="videos">${icons.film(18)}${t('allVideos')}</button>
    </section>
    <footer class="foot">
      <button class="btn ghost" data-act="open">${prismMark(16)}${t('openPrism')}</button>
      <span class="spacer"></span>
      <button class="btn ghost icon" data-act="options" title="${t('options')}" aria-label="${t('options')}">${icons.gear(16)}</button>
    </footer>`;
  fillDownloads();
  if (typing) document.getElementById('link')?.focus();
}

async function load(): Promise<void> {
  const s = await sendInternal<PopupState>({ kind: 'popupState', tabId });
  if (s) {
    state = s;
    render();
  }
}

/** Only the media list again: the rest of the popup (and what has focus there) stays. */
function renderMedia(): void {
  const section = document.getElementById('media-section');
  if (!state || !section) return render();
  section.innerHTML = mediaSection(state.media);
}

/** The page found more media, or moved on: the list follows (several arrivals, one refresh). */
let followTimer: ReturnType<typeof setTimeout> | undefined;
function follow(): void {
  clearTimeout(followTimer);
  followTimer = setTimeout(async () => {
    // Not while a quality list is open: it would close under the pointer.
    if (document.activeElement instanceof HTMLSelectElement) return follow();
    const s = await sendInternal<PopupState>({ kind: 'popupState', tabId });
    if (!s || !state) return;
    state.media = s.media;
    renderMedia();
  }, 700);
}

async function refreshStatus(): Promise<void> {
  const c = await sendInternal<ConnectionInfo>({ kind: 'refreshStatus' });
  if (c && state) {
    state.connection = c;
    render();
  }
}

async function act(el: HTMLElement): Promise<void> {
  if (busy) return;
  const a = el.dataset.act;
  if (a === 'options') {
    await api.runtime.openOptionsPage();
    return;
  }
  if (a === 'add' && !link.trim()) {
    document.getElementById('link')?.focus();
    return;
  }
  busy = true;
  (el as HTMLButtonElement).disabled = true;
  try {
    let r: ActionResult | undefined;
    switch (a) {
      case 'media':
        r = await sendInternal<ActionResult>({ kind: 'downloadMedia', tabId, key: el.dataset.key! });
        if (r?.ok) toast(t('sentToPrism'));
        break;
      case 'add':
        r = await sendInternal<ActionResult>({ kind: 'addLink', url: link, tabId });
        if (r?.ok) {
          link = '';
          (document.getElementById('link') as HTMLInputElement).value = '';
          toast(t('sentToPrism'));
        }
        break;
      case 'control':
        r = await sendInternal<ActionResult>({ kind: 'controlDownload', downloadId: el.dataset.id!, action: el.dataset.do as DownloadAction });
        break;
      case 'clear':
        r = await sendInternal<ActionResult>({ kind: 'clearMedia', tabId });
        if (r?.ok && state) {
          state.media = [];
          chosen.clear();
          renderMedia();
        }
        break;
      case 'collect':
        r = await sendInternal<ActionResult>({ kind: 'collect', tabId, mode: el.dataset.mode as BatchKind });
        if (r?.ok) toast(r.count === 1 ? t('sentOne') : r.count ? t('sentMany', String(r.count)) : t('nothingFound'));
        break;
      case 'open':
      case 'launch':
        r = await sendInternal<ActionResult>({ kind: 'openApp', page: 'main' });
        if (r?.ok) {
          if (a === 'open') window.close();
          else await refreshStatus();
        }
        break;
      case 'retry':
        await refreshStatus();
        r = { ok: true };
        break;
    }
    if (r && !r.ok) toast(r.error ?? t('somethingWentWrong'), true);
    if (!r) toast(t('extensionRestarting'), true);
  } finally {
    busy = false;
    (el as HTMLButtonElement).disabled = false;
    if (a !== 'retry' && a !== 'launch') void refreshStatus();
  }
}

app.addEventListener('click', (e) => {
  const el = (e.target as HTMLElement).closest<HTMLElement>('[data-act]');
  if (el) void act(el);
});
app.addEventListener('input', (e) => {
  const field = e.target as HTMLInputElement;
  if (field.id === 'link') link = field.value;
});
app.addEventListener('keydown', (e) => {
  if (e.key === 'Enter' && (e.target as HTMLElement).id === 'link') app.querySelector<HTMLElement>('[data-act="add"]')?.click();
});
app.addEventListener('change', async (e) => {
  const t = e.target as HTMLInputElement;
  if (t instanceof HTMLSelectElement && t.dataset.fam) {
    chosen.set(t.dataset.fam, t.value);
    renderMedia();
    return;
  }
  if (t.id === 'capture') {
    await sendInternal({ kind: 'setPaused', paused: !t.checked });
    await load();
  }
});

api.runtime.onMessage.addListener((msg: { kind?: string; tabId?: number }) => {
  if (msg?.kind === 'mediaChanged' && msg.tabId === tabId) follow();
  return false;
});

(async () => {
  const q = new URLSearchParams(location.search).get('tabId');
  if (q) tabId = Number(q);
  else {
    const [tab] = await api.tabs.query({ active: true, currentWindow: true });
    tabId = tab?.id ?? -1;
  }
  await load();
  await refreshStatus();
  await followDownloads();
})();

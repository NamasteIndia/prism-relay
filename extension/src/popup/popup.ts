import { setDocumentLanguage, t } from '../shared/i18n';
import { api, sendInternal } from '../shared/api';
import { icons, prismMark } from '../shared/icons';
import { filenameFromUrl } from '../shared/rules';
import { type MediaItem, type StreamFamily, groupStreams, humanSize, variantLabel } from '../shared/media';
import type { ActionResult, ConnectionInfo, PageImage, PopupState } from '../shared/messages';
import { downloadAction, fileKind, forTab, graph, pingLevel, sameRows, shortTime, splitSpeed } from '../shared/downloads';
import type { BatchKind, ControlRequest, DownloadsReply, DownloadsTab, PopupDownload, RelayStatus } from '../shared/protocol';
import { reloadIfBehind } from '../shared/refresh';
import { applyTheme } from '../shared/theme';

applyTheme();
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
let linkOpen = false;

type View = 'tasks' | 'sniffer';
type Sniffed = 'all' | 'video' | 'audio' | 'image';
let view: View = 'tasks';
let tab: DownloadsTab = 'active';
let sniffed: Sniffed = 'all';
/** The page's pictures, read when the popup opens and when the page changes. */
let images: PageImage[] = [];
/** The ones Clear took off the list. */
const cleared = new Set<string>();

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
  if (c.state === 'connected') return `<button class="chip ok" id="conn" data-state="connected" data-act="open" title="${esc(t('openPrism'))}"><span class="dot"></span>${t('connected')}${c.appVersion ? ` · v${esc(c.appVersion)}` : ''}</button>`;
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

function imageRow(i: PageImage): string {
  const name = filenameFromUrl(i.url) || i.alt || t('image');
  const type = /\.([a-z]{3,4})$/i.exec(name)?.[1]?.toUpperCase();
  return `<div class="media" data-image="${esc(i.url)}">
    <span class="kind image">${icons.image(16)}<img src="${esc(i.url)}" alt="" loading="lazy" referrerpolicy="no-referrer"></span>
    <span class="tx"><span class="name" title="${esc(i.alt || i.url)}">${esc(name)}</span><span class="meta">${[type, `${i.width} × ${i.height}`].filter(Boolean).join(' · ')}</span></span>
    <button class="btn" data-act="image" data-url="${esc(i.url)}">${icons.download(14)}${t('download')}</button>
  </div>`;
}

const isAudio = (g: StreamFamily): boolean => g.primary.kind === 'audio';

function pressed(on: boolean): string {
  return `aria-pressed="${on}"`;
}

/** What the Sniffer holds: the streams seen, then the page's pictures. */
function resources(): { streams: StreamFamily[]; pictures: PageImage[]; count: number } {
  const streams = groupStreams(state?.media ?? []);
  const pictures = images.filter((i) => !cleared.has(i.url));
  return { streams, pictures, count: streams.length + pictures.length };
}

function mediaSection(): string {
  const { streams, pictures, count } = resources();
  const shown = sniffed === 'image' ? [] : streams.filter((g) => sniffed === 'all' || isAudio(g) === (sniffed === 'audio'));
  const rows = [...shown.map(mediaRow), ...(sniffed === 'all' || sniffed === 'image' ? pictures.map(imageRow) : [])];
  const choice = (id: Sniffed, label: string) => `<button data-act="sniffed" data-id="${id}" ${pressed(sniffed === id)}>${label}</button>`;
  return `<div class="head"><h2>${t('media')} <span class="count" id="media-count">${count}</span></h2>
      <div class="seg" role="group" aria-label="${esc(t('mediaOnPage'))}">${choice('all', t('all'))}${choice('video', t('video'))}${choice('audio', t('audio'))}${choice('image', t('images'))}</div></div>
    <div class="glass box">
      <div class="list" id="media">${
        rows.length ? rows.join('') : `<div class="empty">${icons.sniffer(26)}<b>${t(sniffed === 'image' ? 'noImages' : 'noMedia')}</b>${sniffed === 'image' ? '' : t('playMediaHint')}</div>`
      }</div>
      ${count ? `<button class="more" data-act="clear" title="${esc(t('clearMediaHint'))}">${icons.trash(14)}${t('clearMedia')}</button>` : ''}
    </div>
    <div class="grab">
      <button class="btn" data-act="collect" data-mode="links">${icons.link(16)}${t('allLinks')}</button>
      <button class="btn" data-act="collect" data-mode="images">${icons.image(16)}${t('allImages')}</button>
      <button class="btn" data-act="collect" data-mode="videos">${icons.film(16)}${t('allVideos')}</button>
    </div>`;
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
  return [d.speed ? `${humanSize(d.speed)}/s` : t('statusDownloading'), amount, d.etaSeconds ? shortTime(d.etaSeconds) : ''].filter(Boolean).join(' · ');
}

const FILE_ICONS = { video: icons.film, audio: icons.audio, image: icons.image, archive: icons.archive, document: icons.document, program: icons.program, other: icons.file };

function rowButton(d: PopupDownload, action: ControlRequest['action'], label: string, icon: string): string {
  return `<button class="btn ghost icon" data-act="control" data-id="${esc(d.downloadId)}" data-do="${action}" title="${esc(label)}" aria-label="${esc(`${label}: ${d.name}`)}">${icon}</button>`;
}

function downloadRow(d: PopupDownload): string {
  const action = downloadAction(d.status);
  const kind = fileKind(d.name);
  // An app before 1.3.23 can only pause and resume.
  const newer = !!downloads?.counts;
  return `<div class="dl" data-id="${esc(d.downloadId)}" data-status="${esc(d.status)}">
    <span class="ftype" data-kind="${kind}">${FILE_ICONS[kind](19)}</span>
    <span class="tx"><span class="name" title="${esc(d.name)}">${esc(d.name)}</span>
      <span class="meta"></span>
      <span class="bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-label="${esc(d.name)}"><span></span></span></span>
    <span class="acts">${newer ? rowButton(d, 'reveal', t('openFolder'), icons.folder(16)) : ''}${
      action ? rowButton(d, action, action === 'pause' ? t('pause') : t('resume'), action === 'pause' ? icons.pause(16) : icons.play(16)) : ''
    }${newer ? rowButton(d, 'remove', t('removeFromList'), icons.trash(16)) : ''}</span>
  </div>`;
}

const NO_DOWNLOADS: Record<DownloadsTab, () => string> = {
  active: () => t('noActive'),
  failed: () => t('noFailed'),
  completed: () => t('noCompleted'),
};

function downloadList(): string {
  if (!downloads) {
    const conn = state?.connection.state;
    return !conn || conn === 'connected' || conn === 'unknown' ? '' : `<div class="empty">${icons.tasks(26)}${t('notConnected')}</div>`;
  }
  const list = downloads.downloads;
  return list.length ? list.map(downloadRow).join('') : `<div class="empty">${icons.tasks(26)}${NO_DOWNLOADS[tab]()}</div>`;
}

function tasksSection(): string {
  const choice = (id: DownloadsTab, label: string) => `<button data-act="tab" data-id="${id}" ${pressed(tab === id)}>${label}</button>`;
  return `<div class="head"><h2>${t('downloads')}</h2>
      <div class="seg" role="group" aria-label="${esc(t('downloads'))}">${choice('active', t('tabActive'))}${choice('failed', t('statusFailed'))}${choice('completed', t('statusCompleted'))}</div>
      <button class="btn icon round" data-act="toggleLink" aria-expanded="${linkOpen}" title="${esc(t('pasteLink'))}" aria-label="${esc(t('pasteLink'))}">${icons.plus(16)}</button></div>
    <div class="paste glass" id="paste" ${linkOpen ? '' : 'hidden'}>
      <input id="link" type="text" spellcheck="false" autocomplete="off" placeholder="${esc(t('pasteLink'))}" aria-label="${esc(t('pasteLink'))}" value="${esc(link)}">
      <button class="btn primary" data-act="add">${icons.download(14)}${t('download')}</button>
    </div>
    <div class="glass box">
      <div class="list" id="downloads">${downloadList()}</div>
      <button class="more" id="finished" data-act="tab" data-id="completed" hidden></button>
    </div>`;
}

const POINTS = 60;
const GRAPH = { w: 118, h: 30 };
/** Speeds seen while the popup is open: an app before 1.4.0 doesn't send its own. */
const seen = { upload: [] as number[], download: [] as number[] };
const still = matchMedia('(prefers-reduced-motion: reduce)');

/** The curve behind a speed: a minute of it, moving on by a second with every answer. */
function drawGraph(id: 'up' | 'down', values: number[]): void {
  const svg = document.querySelector<SVGSVGElement>(`.tile[data-tile="${id}"] .graph`);
  if (!svg) return;
  const filled = [...Array<number>(Math.max(0, POINTS - values.length)).fill(0), ...values.slice(-POINTS)];
  const { line, area } = graph(filled, GRAPH.w, GRAPH.h);
  svg.querySelector('.area')!.setAttribute('d', area);
  svg.querySelector('.line')!.setAttribute('d', line);
  svg.classList.toggle('flat', !filled.some((v) => v > 0));
  if (!still.matches) svg.firstElementChild!.animate([{ transform: `translateX(${GRAPH.w / (POINTS - 1)}px)` }, { transform: 'none' }], { duration: 1000, easing: 'linear' });
}

function drawSpeeds(): void {
  const now = { upload: downloads?.uploadSpeed ?? 0, download: downloads?.downloadSpeed ?? 0 };
  for (const k of ['upload', 'download'] as const) {
    seen[k].push(now[k]);
    if (seen[k].length > POINTS) seen[k].shift();
  }
  drawGraph('up', downloads?.speeds?.upload ?? seen.upload);
  drawGraph('down', downloads?.speeds?.download ?? seen.download);
}

const RELAY_TEXT: Record<Exclude<RelayStatus['state'], 'off'>, () => string> = {
  checking: () => t('checking'),
  ok: () => t('connected'),
  key: () => t('relayKey'),
  error: () => t('relayError'),
  unreachable: () => t('relayUnreachable'),
};

/** The Cloudflare relay under the header: there while it is switched on in the app. */
function drawRelay(): void {
  const el = document.getElementById('relay');
  if (!el) return;
  const r = downloads?.relay;
  // A tab being changed has no answer for a moment: what is shown stays.
  if (!downloads && state?.connection.state === 'connected') return;
  el.hidden = !r || r.state === 'off';
  if (!r || r.state === 'off') return;
  const ping = r.state === 'ok' && r.pingMs ? r.pingMs : null;
  el.dataset.state = r.state;
  el.dataset.level = ping ? pingLevel(ping) : '';
  const place = [r.city ?? r.colo, r.country].filter(Boolean).join(', ');
  const pings = (r.pings ?? []).slice(-16);
  const top = Math.max(150, ...pings);
  const trouble = r.cloudflare && r.cloudflare !== 'none' ? t('cloudflareTrouble') : '';
  el.title = [
    `${t('relay')}: ${RELAY_TEXT[r.state]()}${r.error ? ` (${r.error})` : ''}`,
    r.busy ? t('relayBusy') : '',
    r.host,
    place,
    r.ip ? `${t('relayIp')}: ${r.ip}` : '',
    r.exitIp ? `${t('relayExitIp')}: ${r.exitIp}` : '',
    r.cloudflare === 'none' ? t('cloudflareFine') : trouble,
  ].filter(Boolean).join('\n');
  el.querySelector('.what')!.textContent = ping ? t('relay') : `${t('relay')}: ${RELAY_TEXT[r.state]()}`;
  el.querySelector('.ping')!.textContent = ping ? `${ping} ms` : '';
  el.querySelector('.where')!.textContent = trouble || [place, r.ip].filter(Boolean).join(' · ');
  el.querySelector('.pings')!.innerHTML = pings.map((ms) => `<i data-level="${pingLevel(ms)}" style="height:${Math.max(18, Math.min(100, (ms / top) * 100)).toFixed(0)}%"></i>`).join('');
}

/** The four numbers at the top. */
function fillTiles(): void {
  const set = (id: string, [n, unit]: [string, string]) => {
    const el = document.getElementById(id);
    if (el) el.innerHTML = `${esc(n)}<small>${esc(unit)}</small>`;
  };
  const known = downloads?.downloads.reduce((sum, d) => sum + (d.speed ?? 0), 0);
  set('up', splitSpeed(downloads?.uploadSpeed));
  set('down', splitSpeed(downloads?.downloadSpeed ?? known));
  set('active', [String(downloads?.active ?? 0), '']);
  set('resources', [String(resources().count), '']);
}

/** The numbers only: the buttons stay as they are, so focus and clicks survive the updates. */
function fillDownloads(): void {
  fillTiles();
  const finished = document.getElementById('finished');
  if (finished) {
    const n = downloads?.counts?.completed;
    finished.hidden = n === undefined || tab === 'completed';
    if (!finished.hidden) finished.innerHTML = `<span><b>${n}</b> ${t('statusCompleted')}</span>${icons.chevronRight(15)}`;
  }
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

/** Asks for the tab's downloads and shows them; `false` once the app turns out not to know the question. */
async function askDownloads(): Promise<boolean> {
  const asked = tab;
  const r = await sendInternal<DownloadsReply | ActionResult>({ kind: 'downloads', tab });
  if (asked !== tab) return true; // the answer for the tab left meanwhile
  const next = r?.ok && 'downloads' in r ? forTab(r, tab) : null;
  const same = !!next && !!downloads && sameRows(downloads.downloads, next.downloads);
  downloads = next;
  drawSpeeds();
  drawRelay();
  const list = document.getElementById('downloads');
  if (list && !same) list.innerHTML = downloadList();
  fillDownloads();
  // An app from before this list refuses the question: no reason to go on asking.
  return !(r && !r.ok && (r as { code?: string }).code === 'bad_request');
}

async function followDownloads(): Promise<void> {
  if (state?.connection.state === 'connected' && !(await askDownloads())) return;
  setTimeout(() => void followDownloads(), 1000);
}

/** Changes what is shown with the browser's own transition, where it has one. */
function change(draw: () => void): void {
  const doc = document as Document & { startViewTransition?: (draw: () => void) => { finished: Promise<void> } };
  if (still.matches || !doc.startViewTransition) draw();
  else doc.startViewTransition(draw).finished.catch(() => {});
}

function showView(): void {
  const el = document.getElementById('view');
  if (!el) return;
  el.dataset.view = view;
  el.innerHTML = view === 'tasks' ? tasksSection() : mediaSection();
  for (const b of document.querySelectorAll<HTMLElement>('.tabs [data-act="view"]')) b.setAttribute('aria-pressed', String(b.dataset.id === view));
  fillDownloads();
}

const speedGraph = `<svg class="graph flat" viewBox="0 0 ${GRAPH.w} ${GRAPH.h}" preserveAspectRatio="none" aria-hidden="true"><g><path class="area"/><path class="line"/></g></svg>`;

function render(): void {
  if (!state) return;
  const typing = document.activeElement?.id === 'link';
  const { connection, state: st } = state;
  const capturing = st.settings.captureEnabled && !st.paused;
  const capture = !st.settings.captureEnabled ? t('disabledInSettings') : st.paused ? t('capturePaused') : st.settings.captureAll ? t('allOpenInPrism') : t('matchingOpenInPrism');
  app.innerHTML = `
    <header class="top">
      <span class="logo">${prismMark(24)}</span>
      ${chip(connection)}
      <span class="spacer"></span>
      <label class="capture" title="${esc(capture)}"><span>${t('capture')}</span>
        <span class="switch"><input type="checkbox" id="capture" ${capturing ? 'checked' : ''} ${
          st.settings.captureEnabled ? '' : 'disabled'
        } aria-label="${esc(t('captureDownloads'))}"><span></span></span></label>
      <button class="btn icon" data-act="options" title="${esc(t('options'))}" aria-label="${esc(t('options'))}">${icons.gear(16)}</button>
    </header>
    ${alertCard(connection)}
    <button class="relay glass" id="relay" data-act="open" hidden><span class="pulse"><i></i></span><b class="what"></b><b class="ping"></b><span class="pings" aria-hidden="true"></span><span class="where"></span></button>
    <section class="tiles">
      <div class="tile glass" data-tile="up"><span>${t('upload')}</span><b id="up"></b>${speedGraph}</div>
      <div class="tile glass" data-tile="down"><span>${t('download')}</span><b id="down"></b>${speedGraph}</div>
      <button class="tile glass" data-act="view" data-id="tasks"><span>${t('activity')}</span>${icons.activity(16)}<b id="active"></b></button>
      <button class="tile glass" data-act="view" data-id="sniffer"><span>${t('resources')}</span>${icons.sniffer(16)}<b id="resources"></b></button>
    </section>
    <section id="view"></section>
    <nav class="tabs"><div class="seg">
      <button data-act="view" data-id="tasks">${icons.tasks(15)}${t('downloads')}</button>
      <button data-act="view" data-id="sniffer">${icons.sniffer(15)}${t('sniffer')}</button>
      <button data-act="options">${icons.gear(15)}${t('settings')}</button>
    </div></nav>`;
  showView();
  drawRelay();
  if (typing) document.getElementById('link')?.focus();
}

/** Only the media list again: the rest of the popup (and what has focus there) stays. */
function renderMedia(): void {
  if (view === 'sniffer') showView();
  else fillTiles();
}

async function loadImages(): Promise<void> {
  const found = await sendInternal<PageImage[]>({ kind: 'pageImages', tabId });
  if (!Array.isArray(found)) return;
  const changed = found.length !== images.length || found.some((f, i) => f.url !== images[i]!.url);
  images = found;
  if (changed) renderMedia();
}

async function load(): Promise<void> {
  const s = await sendInternal<PopupState>({ kind: 'popupState', tabId });
  if (s) {
    state = s;
    render();
  }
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
    void loadImages();
  }, 700);
}

async function refreshStatus(): Promise<void> {
  const c = await sendInternal<ConnectionInfo>({ kind: 'refreshStatus' });
  if (c && state) {
    const was = state.connection;
    state.connection = c;
    if (was.state !== c.state || was.appVersion !== c.appVersion || was.error !== c.error) render();
  }
}

async function act(el: HTMLElement): Promise<void> {
  if (busy) return;
  const a = el.dataset.act;
  if (a === 'options') {
    await api.runtime.openOptionsPage();
    return;
  }
  if (a === 'view') {
    if (view === el.dataset.id) return;
    view = el.dataset.id as View;
    change(showView);
    return;
  }
  if (a === 'sniffed') {
    sniffed = el.dataset.id as Sniffed;
    change(showView);
    return;
  }
  if (a === 'tab') {
    tab = el.dataset.id as DownloadsTab;
    // Until the answer comes: the tab's downloads aren't these.
    const list = document.getElementById('downloads');
    if (list) list.textContent = '';
    change(() => {
      for (const b of document.querySelectorAll<HTMLElement>('.head [data-act="tab"]')) b.setAttribute('aria-pressed', String(b.dataset.id === tab));
    });
    downloads = null;
    await askDownloads();
    return;
  }
  if (a === 'toggleLink') {
    linkOpen = !linkOpen;
    el.setAttribute('aria-expanded', String(linkOpen));
    document.getElementById('paste')!.hidden = !linkOpen;
    if (linkOpen) document.getElementById('link')?.focus();
    return;
  }
  if (el.dataset.do === 'remove' && !el.dataset.sure) {
    // One more click, so that a slip doesn't stop a download.
    const icon = el.innerHTML;
    el.dataset.sure = '1';
    el.textContent = t('removeSure');
    setTimeout(() => {
      delete el.dataset.sure;
      el.innerHTML = icon;
    }, 3000);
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
      case 'image':
        r = await sendInternal<ActionResult>({ kind: 'downloadImage', tabId, url: el.dataset.url! });
        if (r?.ok) toast(t('sentToPrism'));
        break;
      case 'add':
        r = await sendInternal<ActionResult>({ kind: 'addLink', url: link, tabId });
        if (r?.ok) {
          link = '';
          linkOpen = false;
          (document.getElementById('link') as HTMLInputElement).value = '';
          document.getElementById('paste')!.hidden = true;
          app.querySelector('[data-act="toggleLink"]')?.setAttribute('aria-expanded', 'false');
          toast(t('sentToPrism'));
        }
        break;
      case 'control':
        r = await sendInternal<ActionResult>({ kind: 'controlDownload', downloadId: el.dataset.id!, action: el.dataset.do as ControlRequest['action'] });
        if (r?.ok && el.dataset.do !== 'reveal') await askDownloads();
        break;
      case 'clear':
        r = await sendInternal<ActionResult>({ kind: 'clearMedia', tabId });
        if (r?.ok && state) {
          state.media = [];
          for (const i of images) cleared.add(i.url);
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
// A picture its site won't show here keeps the plain icon behind it.
app.addEventListener('error', (e) => { if (e.target instanceof HTMLImageElement) e.target.remove(); }, true);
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
  const params = new URLSearchParams(location.search);
  if (params.get('view') === 'sniffer') view = 'sniffer';
  const q = params.get('tabId');
  if (q) tabId = Number(q);
  else {
    const [tab] = await api.tabs.query({ active: true, currentWindow: true });
    tabId = tab?.id ?? -1;
  }
  await load();
  // An old background script behind this new popup: reloading closes the popup, the next one works.
  const background = await sendInternal<{ version?: string }>({ kind: 'version' });
  if (background && (await reloadIfBehind(background.version))) return;
  void loadImages();
  await refreshStatus();
  await followDownloads();
})();

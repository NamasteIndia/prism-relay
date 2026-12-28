import { t } from '../shared/i18n';
/**
 * Download capture.
 *
 * Chromium: `downloads.onDeterminingFilename` fires after the response headers
 * and before the Save-As dialog; we hold the download (return true) and pause it
 * (the browser would otherwise go on fetching the file meanwhile), ask the
 * app, and on acceptance cancel + erase it. If the app is unreachable or
 * declines we resume it, call `suggest()` and the browser downloads normally (fail open).
 *
 * Firefox (no onDeterminingFilename): blocking `webRequest.onHeadersReceived`
 * cancels navigations that become a download (`Content-Disposition: attachment`
 * or a type the browser only saves) before the download starts;
 * `downloads.onCreated` + cancel/erase is the backstop for the rest.
 */
import { BypassTracker } from '../shared/bypass';
import { api } from '../shared/api';
import type { NativeError } from '../shared/correlator';
import type { DownloadRequest } from '../shared/protocol';
import { type CaptureCandidate, decideCapture, filenameFromContentDisposition, decideMagnet, filenameFromUrl, isAttachment, isMagnetLink, isSavedByBrowser } from '../shared/rules';
import { showUnreachable } from './badge';
import { CAPTURE_DEADLINE_MARGIN_MS, CAPTURE_TIMEOUT_MS, cookieHeaderFor, tabInfo, userAgent } from './context';
import { native } from './native';
import { type RequestInfo, requestByUrl } from './requests';
import { getState } from './state';

export const bypass = new BypassTracker();

/** Timing of the last hand-off (exposed for diagnostics / e2e). */
export const lastCapture: { url?: string; decidedMs?: number; deliveredMs?: number; result?: string } = {};

function basename(p: string | undefined): string | undefined {
  if (!p) return undefined;
  const b = p.split(/[\\/]/).pop();
  return b || undefined;
}

function sameOrigin(a: string, b: string): boolean {
  try {
    return new URL(a).origin === new URL(b).origin;
  } catch {
    return false;
  }
}

interface HandOffInput {
  candidate: CaptureCandidate;
  req?: RequestInfo;
  incognito: boolean;
  /** Called once the download is to be captured, before the app is asked. */
  hold?: () => Promise<void>;
}

/** `skipped`: the capture rules leave it to the browser, and the app wasn't asked. */
export type HandOff = 'accepted' | 'declined' | 'skipped';

/**
 * The candidate as the app can fetch it, with the addresses it was redirected through. A form whose
 * answer redirects to the file (POST, then GET) is asked for at the file's own address: the form's
 * address without its data gives something else.
 */
function replayable(c: CaptureCandidate, req: RequestInfo | undefined): CaptureCandidate {
  if (!req?.via?.length) return c;
  const form = !!req.originalMethod && req.originalMethod.toUpperCase() !== 'GET';
  return { ...c, via: req.via, ...(form && c.finalUrl ? { url: c.finalUrl } : {}) };
}

/**
 * Decides and, if captured, hands the download to the app.
 * Resolves `accepted` only when the app took it (the caller then cancels the browser download).
 */
export async function maybeHandOff({ candidate: found, req, incognito, hold }: HandOffInput): Promise<HandOff> {
  const candidate = replayable(found, req);
  const t0 = performance.now();
  const giveUpAt = Date.now() + CAPTURE_TIMEOUT_MS;
  const st = await getState();
  const isBypass = bypass.isActive([candidate.url, candidate.finalUrl, req?.originalUrl]);
  const decision = decideCapture(candidate, st.settings, { paused: st.paused, bypass: isBypass });
  lastCapture.url = candidate.url;
  lastCapture.decidedMs = performance.now() - t0;
  delete lastCapture.deliveredMs;
  lastCapture.result = decision.capture ? 'pending' : undefined;
  if (!decision.capture) {
    lastCapture.result = `skipped: ${decision.reason}`;
    console.debug('[prism] not captured:', decision.reason, candidate.url);
    return 'skipped';
  }
  await hold?.();
  const url = candidate.url;
  const finalUrl = candidate.finalUrl && candidate.finalUrl !== url ? candidate.finalUrl : undefined;
  // The page that started the download, as the browser's Referer names it: a download another site
  // started must not gain the SameSite=Strict cookies the browser withheld from it.
  const capture = { initiator: req?.referer || candidate.referrer || undefined };
  const [cookies, finalCookies] = await Promise.all([
    cookieHeaderFor(url, incognito, req && req.url === url ? req.cookie : undefined, capture),
    finalUrl && !sameOrigin(url, finalUrl)
      ? cookieHeaderFor(finalUrl, incognito, req && req.url === finalUrl ? req.cookie : undefined, capture)
      : Promise.resolve(undefined),
  ]);
  const headers: Record<string, string> = {};
  if (req?.origin) headers.Origin = req.origin;
  const msg: DownloadRequest = {
    type: 'download',
    url,
    ...(finalUrl ? { finalUrl } : {}),
    ...(req?.referer || candidate.referrer ? { referrer: req?.referer || candidate.referrer } : {}),
    ...(candidate.pageUrl ? { pageUrl: candidate.pageUrl } : {}),
    ...(candidate.filename ? { filename: candidate.filename } : {}),
    ...(candidate.fileSize && candidate.fileSize > 0 ? { fileSize: candidate.fileSize } : {}),
    ...(candidate.mime ? { mime: candidate.mime } : {}),
    method: 'GET',
    ...(Object.keys(headers).length ? { headers } : {}),
    cookies,
    ...(finalCookies !== undefined ? { finalUrlCookies: finalCookies } : {}),
    userAgent: userAgent(),
    incognito,
    source: 'capture',
  };
  try {
    // The app opens no dialog after the deadline: the browser has the file by then.
    const deadline = giveUpAt - CAPTURE_DEADLINE_MARGIN_MS;
    const reply = await native.request({ ...msg, deadline, deadlineFitsBrowser: true, type: 'download' }, { timeoutMs: Math.max(0, giveUpAt - Date.now()) });
    lastCapture.deliveredMs = performance.now() - t0;
    lastCapture.result = reply.accepted === true ? 'handed off' : 'declined by app';
    return reply.accepted === true ? 'accepted' : 'declined';
  } catch (e) {
    const err = e as NativeError;
    lastCapture.deliveredMs = performance.now() - t0;
    lastCapture.result = `fail-open: ${err.code}`;
    console.warn('[prism] hand-off failed, letting the browser download:', err.code, err.message);
    showUnreachable(true, t('downloadKept', err.code));
    return 'declined';
  }
}

/** Hands a clicked magnet link to the app. False: the page lets the browser open it as usual. */
export async function captureMagnet(url: string, sender: chrome.runtime.MessageSender): Promise<boolean> {
  const giveUpAt = Date.now() + CAPTURE_TIMEOUT_MS;
  const pageUrl = sender.tab?.url ?? sender.url;
  const st = await getState();
  if (!isMagnetLink(url) || !decideMagnet([pageUrl, sender.url], st.settings, st.paused)) return false;
  try {
    const reply = await native.request(
      {
        type: 'download',
        url,
        filename: filenameFromUrl(url),
        ...(pageUrl ? { pageUrl } : {}),
        method: 'GET',
        userAgent: userAgent(),
        incognito: !!sender.tab?.incognito,
        source: 'capture',
        deadline: giveUpAt - CAPTURE_DEADLINE_MARGIN_MS,
        deadlineFitsBrowser: true,
      },
      { timeoutMs: Math.max(0, giveUpAt - Date.now()) },
    );
    return reply.accepted === true;
  } catch (e) {
    const err = e as NativeError;
    console.warn('[prism] magnet hand-off failed, letting the browser open it:', err.code, err.message);
    showUnreachable(true, t('downloadKept', err.code));
    return false;
  }
}

async function cancelAndErase(id: number): Promise<void> {
  try {
    await api.downloads.cancel(id);
  } catch {
    /* already gone */
  }
  // Too late to cancel: the file is on disk, so its entry stays in the browser's list.
  const [left] = await api.downloads.search({ id }).catch(() => []);
  if (left?.state === 'complete') {
    console.warn('[prism] the browser had already finished this download');
    return;
  }
  try {
    await api.downloads.erase({ id });
  } catch {
    /* ignore */
  }
}

// ---- Chromium -------------------------------------------------------------

async function onDetermining(item: chrome.downloads.DownloadItem, suggest: (s?: chrome.downloads.FilenameSuggestion) => void): Promise<void> {
  let released = false;
  let paused = false;
  const release = async () => {
    if (released) return;
    released = true;
    if (paused) await api.downloads.resume(item.id).catch(() => {}); // cancelled, or the user resumed it
    try {
      suggest();
    } catch {
      /* the download may be gone already */
    }
  };
  try {
    if (item.byExtensionId && item.byExtensionId === api.runtime.id) return await release();
    const req = requestByUrl(item.finalUrl) ?? requestByUrl(item.url);
    const tab = await tabInfo(req?.tabId);
    const pageUrl = tab?.url && /^https?:/i.test(tab.url) ? tab.url : item.referrer || undefined;
    const size = item.totalBytes > 0 ? item.totalBytes : item.fileSize > 0 ? item.fileSize : undefined;
    const filename = basename(item.filename) || filenameFromUrl(item.finalUrl || item.url) || undefined;
    const handOff = await maybeHandOff({
      candidate: {
        url: item.url,
        finalUrl: item.finalUrl,
        ...(filename ? { filename } : {}),
        ...(item.mime ? { mime: item.mime } : {}),
        ...(size ? { fileSize: size } : {}),
        ...(pageUrl ? { pageUrl } : {}),
        ...(item.referrer ? { referrer: item.referrer } : {}),
        ...(req?.method ? { method: req.method } : {}),
      },
      ...(req ? { req } : {}),
      incognito: item.incognito,
      // Holding the name doesn't stop the transfer: a small file would be here in full, and a big
      // one well on its way, before Prism even starts.
      hold: async () => {
        try {
          await api.downloads.pause(item.id);
          paused = true;
        } catch {
          /* it goes on in the background, as without the pause */
        }
      },
    });
    if (handOff !== 'accepted') return await release();
    // Cancel before releasing so no Save-As dialog ever appears.
    await cancelAndErase(item.id);
    paused = false;
    await release();
  } catch (e) {
    console.error('[prism] capture error', e);
    await release();
  }
}

export function initChromiumCapture(): boolean {
  const ev = api.downloads.onDeterminingFilename;
  if (!ev) return false;
  ev.addListener((item, suggest) => {
    void onDetermining(item, suggest);
    return true; // async suggest
  });
  return true;
}

// ---- Firefox --------------------------------------------------------------

/**
 * URLs the webRequest path already asked the app about, whatever it answered. Asking again from
 * onCreated about a download the app left to the browser could end with both downloading it.
 */
const asked = new Map<string, number>();
const ASKED_TTL_MS = 30_000;

function markAsked(url: string): void {
  const now = Date.now();
  for (const [k, t] of asked) if (now - t > ASKED_TTL_MS) asked.delete(k);
  asked.set(url, now);
}

function wasAsked(url: string): boolean {
  const t = asked.get(url);
  return t !== undefined && Date.now() - t <= ASKED_TTL_MS;
}

export function initFirefoxCapture(): void {
  const wr = api.webRequest as typeof api.webRequest;
  wr.onHeadersReceived.addListener(
    ((d: chrome.webRequest.OnHeadersReceivedDetails & { incognito?: boolean; documentUrl?: string; originUrl?: string }) => {
      if (d.statusCode !== 200 || d.method !== 'GET') return {};
      const h = (n: string) => d.responseHeaders?.find((x) => x.name.toLowerCase() === n)?.value;
      const cd = h('content-disposition');
      const len = Number(h('content-length'));
      const req = requestByUrl(d.url);
      const filename = filenameFromContentDisposition(cd) || filenameFromUrl(d.url) || undefined;
      // What the browser may show instead is left to downloads.onCreated.
      if (!isAttachment(cd) && !isSavedByBrowser(h('content-type'), filename)) return {};
      const pageUrl = d.documentUrl || d.originUrl;
      return maybeHandOff({
        candidate: {
          url: req?.originalUrl ?? d.url,
          finalUrl: d.url,
          ...(filename ? { filename } : {}),
          ...(h('content-type') ? { mime: h('content-type')!.split(';')[0]!.trim() } : {}),
          ...(len > 0 ? { fileSize: len } : {}),
          ...(pageUrl ? { pageUrl } : {}),
          ...(req?.referer ? { referrer: req.referer } : {}),
          method: d.method,
        },
        ...(req ? { req } : {}),
        incognito: !!d.incognito,
      }).then((handOff) => {
        if (handOff !== 'skipped') markAsked(d.url);
        return handOff === 'accepted' ? { cancel: true } : {};
      });
    }) as unknown as (d: chrome.webRequest.OnHeadersReceivedDetails) => chrome.webRequest.BlockingResponse | undefined,
    { urls: ['<all_urls>'], types: ['main_frame', 'sub_frame'] as chrome.webRequest.ResourceType[] },
    ['blocking', 'responseHeaders'] as chrome.webRequest.OnHeadersReceivedOptions[],
  );

  api.downloads.onCreated.addListener((item) => {
    void (async () => {
      if (item.state !== 'in_progress' || wasAsked(item.url)) return;
      const req = requestByUrl(item.url);
      const filename = basename(item.filename) || filenameFromUrl(item.url) || undefined;
      const size = item.totalBytes > 0 ? item.totalBytes : undefined;
      const handOff = await maybeHandOff({
        candidate: {
          url: req?.originalUrl ?? item.url,
          finalUrl: item.url,
          ...(filename ? { filename } : {}),
          ...(item.mime ? { mime: item.mime } : {}),
          ...(size ? { fileSize: size } : {}),
          ...(item.referrer ? { referrer: item.referrer, pageUrl: item.referrer } : {}),
          ...(req?.method ? { method: req.method } : {}),
        },
        ...(req ? { req } : {}),
        incognito: item.incognito,
      });
      if (handOff === 'accepted') await cancelAndErase(item.id);
    })();
  });
}

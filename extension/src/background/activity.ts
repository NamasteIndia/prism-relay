/**
 * Follows the app's downloads and uploads for the toolbar icon. While nothing downloads, one request waits in
 * the app until something does; then the numbers are asked for every two seconds. While the app is
 * closed, the host (which only looks for a file then) is asked every few seconds whether it is back.
 */
import { api } from '../shared/api';
import { NativeError } from '../shared/correlator';
import { streamRowCount } from '../shared/media';
import type { ActivityReply } from '../shared/protocol';
import { clearTabBadge, moves, setTabCount, showActivity } from './badge';
import { native } from './native';
import { getTabMedia } from './sniffer';

/** The app answers a waiting request after 50 s at the latest. */
const WAIT_TIMEOUT_MS = 58_000;
const EVERY_MS = 2000;
const APP_CLOSED_MS = 5000;
/** Asking again soon can't help: there is no host, or the app is from before 1.3.20. */
const GIVE_UP = new Set(['host_missing', 'host_forbidden', 'bad_request']);

const pause = (ms: number) => new Promise((done) => setTimeout(done, ms));

let following = false;

/** Shows the numbers, and swaps every tab's count of videos for them and back. */
async function show(next: ActivityReply | null): Promise<void> {
  if (!showActivity(next)) return;
  const busy = moves(next);
  const tabs = await api.tabs.query({}).catch(() => []);
  for (const { id } of tabs) {
    if (id === undefined) continue;
    if (busy) clearTabBadge(id);
    else setTabCount(id, streamRowCount(await getTabMedia(id)));
  }
}

/** Runs for as long as there is a host to ask; called again whenever the app says hello. */
export async function followActivity(): Promise<void> {
  if (following) return;
  following = true;
  let wait = false;
  try {
    for (;;) {
      const asked = Date.now();
      try {
        const now: ActivityReply = await native.request({ type: 'activity', wait }, { noLaunch: true, timeoutMs: wait ? WAIT_TIMEOUT_MS : 5000 });
        await show(now);
        // Also after an answer that didn't wait, so this can never turn into a busy loop.
        wait = !moves(now);
        if (!wait || Date.now() - asked < EVERY_MS) await pause(EVERY_MS);
      } catch (e) {
        // One slow or lost answer must not end it: the next hello may be a minute away.
        const code = e instanceof NativeError ? e.code : 'error';
        console.debug('[prism] no answer about downloads:', code);
        await show(null);
        if (GIVE_UP.has(code)) return;
        wait = false;
        await pause(APP_CLOSED_MS);
      }
    }
  } finally {
    following = false;
  }
}

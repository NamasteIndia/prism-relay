/**
 * Follows the app's downloads for the toolbar icon. While nothing downloads, one request waits in
 * the app until something does; then the numbers are asked for every two seconds.
 */
import { api } from '../shared/api';
import { NativeError } from '../shared/correlator';
import { streamRowCount } from '../shared/media';
import type { ActivityReply } from '../shared/protocol';
import { clearTabBadge, setTabCount, showActivity } from './badge';
import { native } from './native';
import { getTabMedia } from './sniffer';

/** The app answers a waiting request after 50 s at the latest. */
const WAIT_TIMEOUT_MS = 58_000;
const EVERY_MS = 2000;

let following = false;

/** Shows the numbers, and swaps every tab's count of videos for them and back. */
async function show(next: ActivityReply | null): Promise<void> {
  if (!showActivity(next)) return;
  const busy = !!next && next.active > 0;
  const tabs = await api.tabs.query({}).catch(() => []);
  for (const { id } of tabs) {
    if (id === undefined) continue;
    if (busy) clearTabBadge(id);
    else setTabCount(id, streamRowCount(await getTabMedia(id)));
  }
}

/** Runs until the app stops answering; called again whenever it says hello. */
export async function followActivity(): Promise<void> {
  if (following) return;
  following = true;
  let wait = false;
  try {
    for (;;) {
      const asked = Date.now();
      const now: ActivityReply = await native.request({ type: 'activity', wait }, { noLaunch: true, timeoutMs: wait ? WAIT_TIMEOUT_MS : 5000 });
      await show(now);
      // Also after an answer that didn't wait, so this can never turn into a busy loop.
      wait = now.active === 0;
      if (!wait || Date.now() - asked < EVERY_MS) await new Promise((done) => setTimeout(done, EVERY_MS));
    }
  } catch (e) {
    // The app closed, or it is one from before 1.3.20, which doesn't know the question.
    console.debug('[prism] not following downloads:', e instanceof NativeError ? e.code : e);
    await show(null);
  } finally {
    following = false;
  }
}

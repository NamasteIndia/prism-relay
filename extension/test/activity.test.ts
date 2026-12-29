import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { NativeError } from '../src/shared/correlator';
import type { ActivityReply } from '../src/shared/protocol';

const h = vi.hoisted(() => ({
  global: { text: '', title: '' },
  tabs: new Map<number, string | null>(),
  request: vi.fn(),
}));

vi.mock('../src/shared/api', () => ({
  api: {
    action: {
      setBadgeText: async ({ tabId, text }: { tabId?: number; text: string | null }) => {
        if (tabId === undefined) h.global.text = text ?? '';
        else h.tabs.set(tabId, text);
      },
      setBadgeBackgroundColor: async () => {},
      setBadgeTextColor: async () => {},
      setTitle: async ({ title }: { title: string }) => void (h.global.title = title),
    },
    tabs: { query: async () => [{ id: 1 }, { id: 2 }] },
  },
}));
vi.mock('../src/background/native', () => ({ native: { request: h.request } }));
vi.mock('../src/background/sniffer', () => ({
  getTabMedia: async (tabId: number) => (tabId === 1 ? [{ key: 'a', url: 'https://e.com/a.mp4', kind: 'video', name: 'a.mp4', ts: 1 }] : []),
}));

const { followActivity } = await import('../src/background/activity');
const { activityText, activityTitle, setTabCount, showUnreachable } = await import('../src/background/badge');

const reply = (active: number, percent: number | null = null): ActivityReply => ({ ok: true, active, percent, speed: active ? 2_097_152 : 0, etaSeconds: active ? 200 : null });

describe('downloads on the toolbar icon', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    h.request.mockReset();
    h.tabs.clear();
  });
  afterEach(() => vi.useRealTimers());

  it('writes the progress and the details', () => {
    expect(activityText(reply(1, 41.9))).toBe('41%');
    expect(activityText(reply(1, 100))).toBe('99%');
    expect(activityText(reply(1))).toBe('↓');
    expect(activityTitle(reply(2, 41.9))).toBe('Prism Relay — Downloading 2 files · 41% · 2.0 MB/s · 3m 20s');
    expect(activityTitle(reply(1))).toContain('Downloading 1 file · 2.0 MB/s');
  });

  it('waits in the app while idle, takes over from the video count, and gives it back', async () => {
    let start!: (r: ActivityReply) => void;
    let stop!: (e: Error) => void;
    h.request
      .mockResolvedValueOnce(reply(0))
      .mockReturnValueOnce(new Promise((r) => (start = r)))
      .mockResolvedValueOnce(reply(1, 60))
      .mockResolvedValueOnce(reply(0))
      .mockReturnValueOnce(new Promise((_, r) => (stop = r)));
    setTabCount(1, 1);
    expect(h.tabs.get(1)).toBe('1');
    const running = followActivity();
    void followActivity(); // a second hello doesn't start a second loop
    await vi.advanceTimersByTimeAsync(2000);
    expect(h.request.mock.calls.map(([m]) => m.wait)).toEqual([false, true]);

    start(reply(1, 10));
    await vi.advanceTimersByTimeAsync(0);
    expect(h.global.text).toBe('10%');
    expect(h.tabs.get(1)).toBeNull();
    setTabCount(1, 1); // a video found meanwhile doesn't cover the progress
    expect(h.tabs.get(1)).toBeNull();

    await vi.advanceTimersByTimeAsync(2000);
    expect(h.global.text).toBe('60%');
    await vi.advanceTimersByTimeAsync(2000);
    expect(h.global).toEqual({ text: '', title: 'Prism Relay' });
    expect(h.tabs.get(1)).toBe('1');
    expect(h.tabs.get(2)).toBeNull();

    await vi.advanceTimersByTimeAsync(2000);
    stop(new NativeError('host_missing', 'uninstalled'));
    await running;
    expect(h.request).toHaveBeenCalledTimes(5);
  });

  it('clears the progress when the app closes, and shows it again once the app is back', async () => {
    h.request
      .mockResolvedValueOnce(reply(1, 10))
      .mockRejectedValueOnce(new NativeError('app_not_running', 'closed'))
      .mockRejectedValueOnce(new NativeError('timeout', 'busy'))
      .mockResolvedValueOnce(reply(1, 30))
      .mockRejectedValueOnce(new NativeError('bad_request', 'an older app'));
    const running = followActivity();
    await vi.advanceTimersByTimeAsync(2000);
    expect(h.global.text).toBe('');
    await vi.advanceTimersByTimeAsync(10_000);
    expect(h.global.text).toBe('30%');
    await vi.advanceTimersByTimeAsync(2000);
    await running;
    expect(h.request).toHaveBeenCalledTimes(5);
    expect(h.global.text).toBe('');
    showUnreachable(true);
    expect(h.global.text).toBe('!');
  });
});

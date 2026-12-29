import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { NativeError } from '../src/shared/correlator';
import type { ActivityReply } from '../src/shared/protocol';

const h = vi.hoisted(() => ({
  global: { text: '', title: '' },
  colors: new Map<number | undefined, string>(),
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
      setBadgeBackgroundColor: async ({ tabId, color }: { tabId?: number; color: string }) => void h.colors.set(tabId, color),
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
const { activityBadge, activityTitle, setTabCount, showUnreachable } = await import('../src/background/badge');

const reply = (active: number, percent: number | null = null): ActivityReply => ({ ok: true, active, percent, speed: active ? 2_097_152 : 0, etaSeconds: active ? 200 : null });

describe('downloads on the toolbar icon', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    h.request.mockReset();
    h.tabs.clear();
  });
  afterEach(() => vi.useRealTimers());

  it('counts downloads in green and uploads in red', () => {
    const [green, red] = ['#0f8a5f', '#e5484d'];
    expect(activityBadge(reply(3, 41.9), true)).toEqual({ text: '3', color: green });
    expect(activityBadge(reply(120), false).text).toBe('99+');
    expect(activityBadge({ ...reply(0), uploads: 2 }, false)).toEqual({ text: '2', color: red });
    const both = { ...reply(3), uploads: 2 };
    expect([activityBadge(both, false), activityBadge(both, true)]).toEqual([{ text: '3', color: green }, { text: '2', color: red }]);
    expect(activityTitle({ ...reply(0), uploads: 2, uploadSpeed: 1_048_576 })).toBe('Prism Relay — Uploading 2 torrents · 1.0 MB/s');
    expect(activityTitle({ ...reply(1, 100), uploads: 1 })).toBe('Prism Relay — Downloading 1 file · 99% · 2.0 MB/s · 3m 20s\nUploading 1 torrent');
  });

  it('shows both in turns, on every tab, while there are both', async () => {
    const both = { ...reply(3), uploads: 2 };
    h.request.mockResolvedValueOnce(both).mockResolvedValueOnce(both).mockResolvedValueOnce(both).mockResolvedValueOnce({ ...reply(0), uploads: 1 }).mockRejectedValueOnce(new NativeError('bad_request', ''));
    const running = followActivity();
    const seen: unknown[] = [];
    for (let i = 0; i < 4; i++) {
      await vi.advanceTimersByTimeAsync(i ? 2000 : 0);
      seen.push([h.global.text, h.colors.get(undefined) === h.colors.get(1) && h.colors.get(1)]);
    }
    expect(seen).toEqual([['3', '#0f8a5f'], ['2', '#e5484d'], ['3', '#0f8a5f'], ['1', '#e5484d']]);
    await vi.advanceTimersByTimeAsync(2000);
    await running;
  });

  it('writes the details', () => {
    expect(activityTitle(reply(2, 41.9))).toBe('Prism Relay — Downloading 2 files · 41% · 2.0 MB/s · 3m 20s');
    expect(activityTitle(reply(1))).toContain('Downloading 1 file · 2.0 MB/s');
  });

  it('waits in the app while idle, takes over from the video count, and gives it back', async () => {
    let start!: (r: ActivityReply) => void;
    let stop!: (e: Error) => void;
    h.request
      .mockResolvedValueOnce(reply(0))
      .mockReturnValueOnce(new Promise((r) => (start = r)))
      .mockResolvedValueOnce(reply(2, 60))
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
    expect(h.global.text).toBe('1');
    expect(h.tabs.get(1)).toBeNull();
    setTabCount(1, 1); // a video found meanwhile doesn't cover the progress
    expect(h.tabs.get(1)).toBeNull();

    await vi.advanceTimersByTimeAsync(2000);
    expect(h.global.text).toBe('2');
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
    expect(h.global.text).toBe('1');
    await vi.advanceTimersByTimeAsync(2000);
    await running;
    expect(h.request).toHaveBeenCalledTimes(5);
    expect(h.global.text).toBe('');
    showUnreachable(true);
    expect(h.global.text).toBe('!');
  });
});

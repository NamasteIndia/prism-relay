import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_SETTINGS } from '../src/shared/settings';

// The browser and Prism must never both download a file: the browser's own download stands still
// while the app decides, and the app is asked once.
const calls: string[] = [];
let state = 'in_progress';
type Listener = (...args: never[]) => unknown;
const listeners: Record<string, Listener> = {};
const on = (name: string) => ({ addListener: (l: Listener) => (listeners[name] = l) });
const step = (name: string) => vi.fn(async () => void calls.push(name));
(globalThis as unknown as { chrome: unknown }).chrome = {
  runtime: { id: 'self', getManifest: () => ({ version: '0.0.0' }) },
  storage: { local: { get: async () => ({}), set: async () => {} }, onChanged: { addListener: () => {} } },
  cookies: { getAll: async () => [], getAllCookieStores: async () => [] },
  downloads: {
    pause: step('pause'),
    resume: step('resume'),
    cancel: step('cancel'),
    erase: step('erase'),
    search: async () => [{ state }],
    onDeterminingFilename: on('determining'),
    onCreated: on('created'),
  },
  webRequest: { onHeadersReceived: on('headers') },
};

let answer: () => Promise<{ accepted: boolean }>;
const request = vi.fn(async (_msg: { deadline: number }, _opts: { timeoutMs: number }) => {
  calls.push('ask');
  return answer();
});
vi.mock('../src/background/native', () => ({ native: { request: (m: { deadline: number }, o: { timeoutMs: number }) => request(m, o) } }));
vi.mock('../src/background/badge', () => ({ showUnreachable: () => {} }));
vi.mock('../src/background/state', () => ({ getState: async () => ({ settings: DEFAULT_SETTINGS, paused: false }), getConnection: () => ({ state: 'connected' }) }));

const { initChromiumCapture, initFirefoxCapture } = await import('../src/background/capture');
initChromiumCapture();
initFirefoxCapture();

beforeEach(() => {
  calls.length = 0;
  state = 'in_progress';
  request.mockClear();
  answer = async () => ({ accepted: true });
});

const item = (url: string) => ({ id: 1, url, finalUrl: url, filename: url.split('/').pop(), totalBytes: 10, fileSize: 10, state, incognito: false });

describe('Chromium', () => {
  const determine = (url: string) =>
    new Promise<void>((done) => {
      (listeners.determining as (i: unknown, s: () => void) => void)(item(url), () => {
        calls.push('suggest');
        done();
      });
    });

  it('pauses the browser download before asking, and removes it once Prism has it', async () => {
    await determine('https://a.example/a.zip');
    expect(calls).toEqual(['pause', 'ask', 'cancel', 'erase', 'suggest']);
  });
  it('lets the browser go on when Prism declines or cannot be reached', async () => {
    answer = async () => ({ accepted: false });
    await determine('https://a.example/a.zip');
    expect(calls).toEqual(['pause', 'ask', 'resume', 'suggest']);
    calls.length = 0;
    answer = async () => Promise.reject(Object.assign(new Error('x'), { code: 'timeout' }));
    await determine('https://a.example/a.zip');
    expect(calls).toEqual(['pause', 'ask', 'resume', 'suggest']);
  });
  it('does not touch a download that is not captured', async () => {
    await determine('https://a.example/a.unknown');
    expect(calls).toEqual(['suggest']);
  });
  it('stops waiting before Chromium does (15 s)', async () => {
    const t = Date.now();
    await determine('https://a.example/a.zip');
    const [msg, opts] = request.mock.calls[0]!;
    expect(opts.timeoutMs).toBeLessThanOrEqual(14_000);
    expect(msg).toMatchObject({ deadlineFitsBrowser: true });
    expect(msg.deadline - t).toBeLessThan(13_500);
  });
  it('keeps the entry of a file the browser had already finished', async () => {
    state = 'complete';
    await determine('https://a.example/a.zip');
    expect(calls).toEqual(['pause', 'ask', 'cancel', 'suggest']);
  });
});

describe('Firefox', () => {
  const headers = (url: string, h: Record<string, string>) =>
    (listeners.headers as (d: unknown) => unknown)({ url, statusCode: 200, method: 'GET', responseHeaders: Object.entries(h).map(([name, value]) => ({ name, value })) });
  const created = async (url: string) => {
    (listeners.created as (i: unknown) => void)(item(url));
    await new Promise((r) => setTimeout(r, 20));
  };

  it('takes a plain link to an archive before the browser starts it', async () => {
    expect(await headers('https://f.example/1.zip', { 'Content-Type': 'application/zip' })).toEqual({ cancel: true });
    expect(calls).toEqual(['ask']);
  });
  it('leaves a page the browser may show alone', async () => {
    expect(await headers('https://f.example/1.pdf', { 'Content-Type': 'application/pdf' })).toEqual({});
    expect(await headers('https://f.example/1.mp4', { 'Content-Type': 'application/octet-stream' })).toEqual({});
    expect(calls).toEqual([]);
  });
  it('does not ask again about a download Prism left to the browser', async () => {
    answer = async () => ({ accepted: false });
    expect(await headers('https://f.example/2.zip', { 'Content-Disposition': 'attachment' })).toEqual({});
    answer = async () => ({ accepted: true });
    await created('https://f.example/2.zip');
    expect(calls).toEqual(['ask']);
  });
  it('still takes a download that only shows up once started', async () => {
    await created('https://f.example/3.zip');
    expect(calls).toEqual(['ask', 'cancel', 'erase']);
  });
});

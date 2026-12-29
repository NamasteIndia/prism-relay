import { beforeEach, describe, expect, it, vi } from 'vitest';

const store: Record<string, unknown> = {};
const reload = vi.fn();
let installType = 'development';
vi.mock('../src/shared/api', () => ({
  IS_FIREFOX: false,
  api: {
    management: { getSelf: async () => ({ installType }) },
    runtime: { getManifest: () => ({ version: '1.0.0' }), getURL: (p: string) => `ext:/${p}`, reload: () => reload() },
    storage: { local: { get: async (k: string) => ({ [k]: store[k] }), set: async (v: object) => void Object.assign(store, v) } },
  },
}));

import { reloadIfBehind, reloadIfUpdated } from '../src/shared/refresh';

const folder = (body: string) => vi.stubGlobal('fetch', async () => new Response(body));

describe('reloading after an update', () => {
  beforeEach(() => {
    for (const k of Object.keys(store)) delete store[k];
    reload.mockClear();
    installType = 'development';
  });

  it('reloads once when the folder holds another version', async () => {
    folder('{"version":"1.0.0"}');
    expect(await reloadIfUpdated()).toBe(false);
    folder('{"version":"1.0.1"}');
    expect(await reloadIfUpdated()).toBe(true);
    expect(await reloadIfUpdated()).toBe(false);
    folder('{"version":"1.0.2"}');
    expect(await reloadIfUpdated()).toBe(true);
    expect(reload).toHaveBeenCalledTimes(2);
  });

  it('leaves a half-written manifest and a store copy alone', async () => {
    folder('{"vers');
    expect(await reloadIfUpdated()).toBe(false);
    installType = 'normal';
    folder('{"version":"1.0.1"}');
    expect(await reloadIfUpdated()).toBe(false);
  });

  it('reloads from a page when the background is an older one', async () => {
    expect(await reloadIfBehind('1.0.0')).toBe(false);
    expect(await reloadIfBehind(undefined)).toBe(true);
    expect(await reloadIfBehind(undefined)).toBe(false);
  });
});

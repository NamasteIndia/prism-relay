/**
 * After an update, Chromium can show an unpacked extension's new pages and go on running its old
 * background script: neither a browser restart nor adding the folder again replaces that, only a
 * reload does. So every script knows the version it was built as, and whoever notices a
 * difference reloads the extension, once per version, so that this can never go round in circles.
 */
import { IS_FIREFOX, api } from './api';

declare const __VERSION__: string;

/** The version of the code that runs, which can be older than the manifest's. */
export const BUILT_VERSION: string = typeof __VERSION__ !== 'undefined' ? __VERSION__ : api.runtime.getManifest().version;

const TRIED_KEY = 'prism.reloadedFor';

/** Reloads the extension for `version`, unless that was tried before. */
export async function reloadFor(version: string): Promise<boolean> {
  const tried = await api.storage.local.get(TRIED_KEY);
  if (tried[TRIED_KEY] === version) return false;
  await api.storage.local.set({ [TRIED_KEY]: version });
  api.runtime.reload();
  return true;
}

/**
 * For the background: reloads when the folder holds another version than the one that runs. The app
 * writes the manifest last, so by then the other files are there. Store copies update by themselves.
 */
export async function reloadIfUpdated(): Promise<boolean> {
  if (IS_FIREFOX) return false;
  const self = await Promise.resolve(api.management?.getSelf?.()).catch(() => undefined);
  if (self?.installType !== 'development') return false;
  const manifest = await fetch(api.runtime.getURL('manifest.json'), { cache: 'no-store' })
    .then((r) => r.json() as Promise<{ version?: string }>)
    .catch(() => undefined); // being written just now: the next look finds it
  return !!manifest?.version && manifest.version !== BUILT_VERSION && reloadFor(manifest.version);
}

/** For the extension's pages: `background` is the version its script reported, if it knows the question. */
export async function reloadIfBehind(background: string | undefined): Promise<boolean> {
  return !IS_FIREFOX && background !== BUILT_VERSION && reloadFor(BUILT_VERSION);
}

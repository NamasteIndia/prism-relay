/**
 * Magnet links: no download starts for them, so the background can't capture them. A click on one
 * is offered to the app here; if the app doesn't take it, the browser opens it as it would have
 * (the system's torrent program).
 */
import { sendInternal } from '../shared/api';
import type { ActionResult } from '../shared/messages';
import { isMagnetLink } from '../shared/rules';
import { held, linkFrom } from './bypass';

let enabled = false;

export function setMagnetCapture(on: boolean): void {
  enabled = on;
}

async function onClick(e: MouseEvent): Promise<void> {
  // Only the user's own click, and only one the page didn't use for something else (a copy button).
  if (!enabled || !e.isTrusted || e.defaultPrevented || e.button !== 0 || held(e)) return;
  const url = linkFrom(e);
  if (!url || !isMagnetLink(url)) return;
  e.preventDefault();
  const r = await sendInternal<ActionResult>({ kind: 'magnet', url });
  if (!r?.ok) location.href = url;
}

export function initMagnets(): void {
  // Bubbling, after the page's own handlers.
  window.addEventListener('click', (e) => void onClick(e));
}

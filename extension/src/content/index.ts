/** Content script (all frames, document_start): bypass modifier, magnet links + video button. */
import { api } from '../shared/api';
import { decideMagnet, isExcluded } from '../shared/rules';
import { STATE_KEY, normalizeState } from '../shared/settings';
import { initBypass, setBypassKey } from './bypass';
import { initMagnets, setMagnetCapture } from './magnet';
import { VideoButton } from './video-button';

declare global {
  interface Window {
    __prismContentLoaded?: boolean;
  }
}

if (!window.__prismContentLoaded) {
  window.__prismContentLoaded = true;
  initBypass();
  initMagnets();
  const button = new VideoButton();

  const apply = (raw: unknown) => {
    const st = normalizeState(raw);
    setBypassKey(st.settings.bypassKey);
    setMagnetCapture(decideMagnet([location.href], st.settings, st.paused));
    button.setVideoSites(st.settings.videoSites);
    button.setStyle(st.settings.videoButtonStyle);
    // Capture switched off, here or in the popup: nothing on the page offers itself either.
    const capturing = st.settings.captureEnabled && !st.paused;
    const enable = () => button.setEnabled(capturing && st.settings.showVideoButton && !isExcluded([location.href], st.settings.excludedSites));
    if (document.documentElement) enable();
    else document.addEventListener('DOMContentLoaded', enable, { once: true });
  };

  api.storage.local
    .get(STATE_KEY)
    .then((r) => apply(r[STATE_KEY]))
    .catch(() => apply(undefined));
  api.storage.onChanged.addListener((changes, area) => {
    if (area === 'local' && changes[STATE_KEY]) apply(changes[STATE_KEY].newValue);
  });
  // Context menu "Download with Prism" on a video that has no downloadable URL (blob:).
  api.runtime.onMessage.addListener((msg: { kind?: string } | undefined, _sender, sendResponse) => {
    if (msg?.kind !== 'showVideoMenu') return false;
    sendResponse({ ok: button.openForContextMenu() });
    return false;
  });
}

# Installing the Prism Relay browser extension

The extension is what makes Prism Relay feel like magic in the browser:

* clicking a download link opens Prism Relay's **Download File** window instead of the browser's
  download bar (hold **Alt** while clicking to let the browser handle it),
* clicking a **magnet link** opens it in Prism Relay (while torrents are on),
* a **Download video** button appears over video players — choose **MP4 + quality** or
  **MP3**,
* right-click menu: *Download with Prism Relay*, *Download all links / images / videos*,
* the toolbar popup shows your downloads as **Active**, **Failed** and **Finished**, with buttons to show one in its
  folder, pause it or take it off the list; **+** downloads a link you paste,
* the toolbar icon shows the **progress** of what downloads now; point at it for speed and time left,
* its **Sniffer** lists the page's pictures and every video and audio stream found on it, one row per stream
  with its qualities to pick from; it follows the page as you move around a site, and **Clear**
  empties it.

<p>
  <img src="../screenshots/extension-popup.webp" width="280" alt="The popup with the running downloads">
  <img src="../screenshots/extension-sniffer.webp" width="280" alt="The Sniffer with the page's video, audio and pictures">
</p>

> The Prism Relay **app must be installed first** — the extension talks to it through a small
> helper that the installer registers. Prism Relay → **Settings → Browser integration** shows the
> status of every browser and repairs it with one click.

> **Easiest way:** Prism Relay guides you through this on first start, and any time from
> **Settings → Browser integration**; the page turns green when the extension connects.

## Chrome, Edge, Brave, Opera, Vivaldi, Helium

Prism Relay comes with its own extension, in a folder it keeps up to date.

1. **Settings → Browser integration** → pick your browser → **Copy path** in the *Load unpacked* step.
2. Open `chrome://extensions` (`edge://extensions`, `brave://extensions`, …).
3. If the Prism from the Chrome Web Store is there, click **Remove** under it: with both
   installed, a file can be downloaded twice.
4. Turn on **Developer mode**, click **Load unpacked**, paste the path and select the folder.
5. Pin it: click the puzzle icon in the toolbar → pin. It should say **Connected**.

![Settings › Browser integration, connected](../screenshots/settings-browser-integration.webp)

After a Prism Relay update, click ↻ next to the extension on that page, or restart the browser.

**Updating from 1.3.17 or earlier:** the extension has an ID of its own since 1.3.18, so the browser
can't update the copy you loaded before. Click **Remove** under it once, then do steps 4 and 5.

**Why not the Chrome Web Store?** The extension there belongs to the original Prism. It works with
Prism Relay but doesn't have this edition's fixes, such as the one against downloading a file twice.

## Firefox, Zen and Waterfox

Open [Prism in Firefox Add-ons](https://addons.mozilla.org/firefox/addon/prism-download-manager/)
and click **Add to Firefox** (Firefox 140 or later). Zen and Waterfox are built on Firefox: the
same page works there, and the add-on updates itself.

### Prefer to add it by hand?

Firefox keeps an extension added by hand only until it restarts, unless it is a Developer
Edition, Nightly or ESR:

* **Try it now (until restart):** open **`about:debugging#/runtime/this-firefox`** →
  **Load Temporary Add-on…** → pick `manifest.json` inside the **`firefox`** folder. Prism Relay →
  Settings → Browser integration shows the folder (it's also in `prism-firefox.zip` on the
  [latest release](https://github.com/NamasteIndia/prism-relay/releases/latest)).
* **Permanent (Firefox Developer Edition / Nightly / ESR):** open `about:config`, set
  `xpinstall.signatures.required` to `false`, then open `about:addons` → gear icon →
  **Install Add-on From File…** → pick `prism-firefox.zip`.

## Already using IDM or another download manager?

Their browser extensions compete for the same downloads. Disable (or remove) the
*IDM Integration Module* or similar extensions in `chrome://extensions`, otherwise they may
grab downloads before Prism Relay sees them.

## Troubleshooting

| Symptom | Fix |
|---|---|
| Popup says **Not connected** / *Prism Relay isn't reachable* | Start Prism Relay (it lives in the tray), then click **Retry** in the popup. Still failing → Prism Relay → Settings → Browser integration → **Repair**, then restart the browser. |
| *Failed to start native messaging host* (Windows) while Prism Relay runs and Browser integration is green | The browser couldn't start Prism Relay's helper. Update Prism Relay: since 1.2.6 the helper no longer needs the Visual C++ Redistributable. Still failing → Windows lacks the `ComSpec` variable, which Chrome needs to start any helper: run `setx ComSpec "%SystemRoot%\system32\cmd.exe"` in a terminal, then quit the browser completely and start it again. Chrome started with `--enable-logging --v=1` writes the reason to its log (search for `launch_context_win`). |
| Downloads still go to the browser | Make sure *Capture downloads* is on in the popup; check the file type is in Settings → File types & capture (e.g. images are not captured by default), or turn on *Every type of file* there; a link that works only once stays in the browser; `blob:` downloads (some web apps) can't be handed over. |
| Magnet links should open in another torrent app | Turn off *Magnet links* in Settings → File types & capture, or hold **Alt** while clicking. |
| No **Download video** button | Hover the video; check *Show video button* in the extension options; reload the page after installing. |
| The settings page still says it's the Chrome Web Store's extension | Remove the store's Prism from the extensions page, then load the folder if you haven't yet. |
| "Extension ID" mismatch in Browser integration | You loaded a modified copy; the right ID is `chjpanhdhamhpmkpfoobpfpbcienngbc`. |

## From the zip file

The folder is also in `prism-chromium.zip` on the
[latest release](https://github.com/NamasteIndia/prism-relay/releases/latest): unzip it into a folder
that stays and load that one. Prism Relay doesn't update a copy you unzipped yourself.

## Privacy

The extension sends a download's address, the page it came from, the browser's user agent
and that site's cookies **only to the Prism Relay app on your own computer** (through native
messaging — no network, no servers, no analytics). This is what lets downloads that need
your login continue in Prism Relay.

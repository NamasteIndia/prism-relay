# Installing Prism Relay

Download the latest version from the **[Releases page](https://github.com/NamasteIndia/prism-relay/releases/latest)**.

| Your system | Download | Notes |
|---|---|---|
| Windows 10 / 11 (64-bit) | `Prism-Relay_<version>_x64-setup.exe` | Recommended. Installs for your user account, no admin rights needed. |
| Windows (IT / all users) | `Prism-Relay_<version>_x64_en-US.msi` | Installs for all users; needs administrator rights. |
| Windows (no install) | `Prism-Relay-<version>-windows-x64-portable.zip` | Unzip anywhere (USB stick works). Settings stay next to `prism-relay.exe`. |

Prism Relay is for Windows. 1.3.18 was the last version with Linux packages; a copy installed from
them keeps working, but gets no more updates.

Every release also contains `SHA256SUMS.txt`, and from 1.2.8 on each file has a build
provenance attestation: see [Verify a download](../../SECURITY.md#verify-a-download).

After installing the app, **install the browser extension** — that is what lets Prism Relay catch
downloads and videos from your browser: [browser-extension.md](browser-extension.md).

---

## Windows

1. Run `Prism-Relay_<version>_x64-setup.exe`.
2. Windows SmartScreen may say *"Windows protected your PC"* because the installer is not
   code-signed with a paid certificate. Click **More info → Run anyway**.
3. Prism Relay starts and shows a short welcome tour. It sits in the system tray (bottom-right)
   while it works.

   <img src="../screenshots/onboarding-light.webp" width="640" alt="The welcome tour at the first start">

The installer also:
* registers Prism Relay with Chrome, Edge, Brave, Opera, Vivaldi, Chromium and Firefox (so the
  extension can talk to the app),
* opens `magnet:` links and `.torrent` files with Prism Relay,
* opens `prism-relay://add?url=<encoded address>` links: the Add window appears with the address filled in,
* adds a Start-menu entry and an uninstaller (Settings → Apps → Prism Relay → Uninstall).

**Portable version:** unzip, run `prism-relay.exe`. Everything (settings, history, tools) stays in
the `data` folder next to it.

## Updating

Install the newer version over the old one — your downloads, queues and settings are kept.
yt-dlp (used for video sites) updates itself automatically in the background.

## Uninstalling

Settings → Apps → Prism Relay → Uninstall (removes the browser registration too).

# Installing Prism Relay

Download the latest version from the **[Releases page](https://github.com/NamasteIndia/prism-relay/releases/latest)**.

| Your system | Download | Notes |
|---|---|---|
| Windows 10 / 11 (64-bit) | `Prism-Relay_<version>_x64-setup.exe` | Recommended. Installs for your user account, no admin rights needed. |
| Windows (IT / all users) | `Prism-Relay_<version>_x64_en-US.msi` | Installs for all users; needs administrator rights. |
| Windows (no install) | `Prism-Relay-<version>-windows-x64-portable.zip` | Unzip anywhere (USB stick works). Settings stay next to `prism-relay.exe`. |
| macOS 11+ — Apple Silicon (M1–M4) | `Prism-Relay_<version>_aarch64.dmg` | |
| macOS 11+ — Intel | `Prism-Relay_<version>_x64.dmg` | |
| Ubuntu, Debian, Mint, Pop!_OS, elementary | `Prism-Relay_<version>_amd64.deb` | |
| Fedora, openSUSE, RHEL | `Prism-Relay-<version>-1.x86_64.rpm` | |
| Any other Linux | `Prism-Relay_<version>_amd64.AppImage` | |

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

The installer also:
* registers Prism Relay with Chrome, Edge, Brave, Opera, Vivaldi, Chromium and Firefox (so the
  extension can talk to the app),
* opens `magnet:` links and `.torrent` files with Prism Relay,
* adds a Start-menu entry and an uninstaller (Settings → Apps → Prism Relay → Uninstall).

**Portable version:** unzip, run `prism-relay.exe`. Everything (settings, history, tools) stays in
the `data` folder next to it.

## macOS

1. Open the `.dmg` and drag **Prism** into **Applications**.
2. The app is not notarized by Apple (that needs a paid developer account), so macOS blocks
   it the first time — it may refuse to open, say it *"is damaged"*, or close it after a few
   seconds. Allow it once, either way:
   * **Terminal (simplest):**
     ```bash
     xattr -dr com.apple.quarantine /Applications/Prism.app
     ```
   * or open Prism Relay once, then **System Settings → Privacy & Security** → scroll down →
     **Open Anyway** next to "Prism was blocked" → confirm with your password.

   Updates installed from inside Prism Relay (it offers them by itself) don't need this again.
3. Optional but recommended for video downloads: `brew install ffmpeg` (Prism Relay can also fetch a
   verified ffmpeg build by itself — Settings → Video & streams → Check tools).

## Linux

**Debian / Ubuntu family**

```bash
sudo apt install ./Prism-Relay_<version>_amd64.deb
```

**Fedora / openSUSE**

```bash
sudo dnf install ./Prism-Relay-<version>-1.x86_64.rpm      # openSUSE: sudo zypper install ./Prism-Relay-*.rpm
```

The package needs any `ffmpeg` (`/usr/bin/ffmpeg`): Fedora's `ffmpeg-free` or the full
`ffmpeg` from RPM Fusion both work, and Prism Relay uses whichever is installed.

**AppImage (any distribution)**

```bash
chmod +x Prism-Relay_<version>_amd64.AppImage
./Prism-Relay_<version>_amd64.AppImage
```

The deb/rpm packages register Prism Relay with Chrome, Chromium, Edge and Firefox for all users;
the app itself also registers Brave, Vivaldi and Opera for your user on every start.
`ffmpeg` is installed as a dependency of the deb/rpm packages (AppImage users: install
`ffmpeg` from your distribution for video features).

The tray icon needs an AppIndicator-capable desktop (KDE, Cinnamon, XFCE, MATE work out of the
box; on GNOME install the *AppIndicator and KStatusNotifierItem Support* extension).

## Updating

Install the newer version over the old one — your downloads, queues and settings are kept.
yt-dlp (used for video sites) updates itself automatically in the background.

## Uninstalling

* **Windows:** Settings → Apps → Prism Relay → Uninstall (removes the browser registration too).
* **macOS:** drag Prism from Applications to the Trash. Settings live in
  `~/Library/Application Support/Prism` if you want to remove them as well.
* **Linux:** `sudo apt remove prism` / `sudo dnf remove prism`; settings live in
  `~/.local/share/prism`.

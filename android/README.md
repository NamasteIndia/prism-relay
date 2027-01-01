# Prism Relay for Android

Downloads links and torrents, through your Cloudflare Worker relay if you like, and goes on with the screen off. It has a
browser of its own, on Mozilla's engine, that blocks ads and trackers. The engine is the Windows app's
(`crates/prism-engine`, `crates/prism-torrent`); the list around it is `crates/prism-android`; this folder holds the Kotlin
app. Android 8 or later, 64-bit.

<p align="center"><img src="../docs/media/android-tour.gif" width="300" alt="A walk through Prism Relay on a phone: downloads, torrents, the browser, the relay and the whole device"></p>

## What it does

- **Downloads** over many connections that pause, resume and go on after the app or the phone was stopped. Share a link from
  any app, or tap one in the browser. Rules: only on Wi-Fi, only while charging, only at night, a speed limit.
- **Torrents:** magnet links and `.torrent` files, with sharing up to a ratio you choose. They can go through the relay, which is
  **experimental, unstable and likely against Cloudflare's terms** ([read this first](../README.md#disclaimer)).
- **Browser:** tabs, private tabs, bookmarks, history, find in page, saved sign-ins, Firefox add-ons such as uBlock Origin, and
  switches for ads, trackers, third-party cookies, tracking codes and pop-ups, for all sites or one.
- **Relay:** your Worker, its regions, strict mode and what it carried. **Pair with PC** scans it from the Windows app.
- **Whole device:** every app, or those you choose, through a V2Ray or WireGuard server, with a kill switch.
- A home screen widget, a Quick Settings tile, a tutorial, and updates from this repository's releases.

**Not on Android:** video sites (yt-dlp), and sending a download from the phone to the PC.

Files go to `Download/Prism Relay`.

## Install

Open the [releases](https://github.com/NamasteIndia/prism-relay/releases), download the newest `Prism-Relay_…_android.apk` and open it
on the phone. Android asks once to allow installing from your browser. Later versions are offered in the app.

Builds of the newest code are attached to the runs of the workflow
[Android](https://github.com/NamasteIndia/prism-relay/actions/workflows/android.yml) as `prism-relay-android`.

### Signing

Android only installs an update when it is signed with the same key as the installed app. An APK you signed yourself is
therefore refused ("App not installed", "signatures do not match") while one with another key is installed: **remove the
installed app first**. That also removes its list and settings; the downloaded files stay.

To sign it yourself, align it, then sign it with `apksigner`. `jarsigner` isn't enough: it only makes the oldest kind of
signature, which Android 11 and later refuse for this app.

```
zipalign -f -p 4 Prism-Relay_1.1.0_android.apk signed.apk
apksigner sign --ks your.keystore signed.apk
```

Better: let GitHub sign every build with your key. Add these secrets to the repository (Settings › Secrets and variables ›
Actions): `ANDROID_KEYSTORE_BASE64` (the output of `base64 -w0 your.keystore`), `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS` and, when it differs, `ANDROID_KEY_PASSWORD`. Keep the keystore safe: without it no update installs
over the app. Until then builds are signed with a key the build machine made, which says nothing about who made them
and is lost when GitHub clears its cache.

## Updates

The app asks GitHub once a day for a newer release and offers it. It installs only when it has the same signature.

Mozilla's engine is in the APK, so its security fixes arrive with new versions of the app:

1. Dependabot looks daily for a new GeckoView and raises it in `gradle/libs.versions.toml` on a branch.
2. The workflow "Android" builds that and uses it on Android 11 and 15.
3. If it passes, "Android engine update" raises the app's version, signs the APK with your key and leaves a **draft release**. A
   comment on Dependabot's pull request links to it.
4. You press **Publish**. Phones are offered the update, and the change is merged into `main`.

On a fork, Dependabot has to be turned on once: Settings › Advanced Security › Dependabot version updates. Step 3 needs the
signing secrets above.

## Build

The workflow "Android" builds the APK and uses it on emulators with `e2e/run.py`. To build it yourself: the Android SDK
with an NDK, Rust with the two targets, and `cargo install cargo-ndk`. Then, from the repository's root:

```
cargo ndk -t arm64-v8a -P 26 -o android/app/src/main/jniLibs build -p prism-android --release
bash android/engine.sh
keytool -genkeypair -keystore android/app/test.keystore -alias test -storepass android -keypass android -keyalg RSA -validity 10000 -dname "CN=Test"
cd android && ./gradlew assembleRelease
```

An emulator needs `-t x86_64` and `-Pabi=x86_64`. `engine.sh` downloads Xray, the V2Ray engine, and checks it.

## The browser

It is GeckoView, the engine of Firefox for Android. An extension inside the app (`assets/shield`) passes what pages load to
`Shield.kt` and that to Brave's `adblock` crate with EasyList and EasyPrivacy, which are downloaded from easylist.to with the first
page and again every four days; until then a few built-in hosts are blocked. Pages load directly, **not through the relay**,
or through the whole device's server while that is on. Saved sign-ins are encrypted with a key that Android keeps.

## How it works

- Kotlin asks the Rust side in JSON (`Native.call`, `Core::call`).
- Downloads run only between `run` and `hold`, which the job that keeps the app awake calls: a user-initiated data
  transfer job from Android 14 on, a foreground service before (`Transfer.kt`). When Android stops the job, for
  example without a network, the downloads wait and go on with its next start.
- A rule that isn't met (`waits_for` in `core.rs`) keeps a download waiting; when all wait for Wi-Fi, the job does too.
- Night downloads start by an alarm (`Night.kt`); nothing runs while they wait.
- The whole device is a `VpnService` (`Device.kt`) that gives its tunnel to Xray, run by `device.rs`. While the server doesn't answer,
  nothing goes around it.
- The screens follow `app/src/design/tokens.css` and its icons. The workflow prints small screenshots in its log
  (`e2e/print_shots.py`).

Based on [Prism](https://github.com/FortoGraphy/prism-download-manager) by Jan Sechovec (@FortoGraphy).

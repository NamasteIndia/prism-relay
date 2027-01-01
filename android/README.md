# Prism Relay for Android

Downloads links through your Cloudflare Worker relay, and goes on with the screen off. It has a browser of its own that
blocks ads and trackers. The engine is the Windows app's (`crates/prism-engine`); the list around it is
`crates/prism-android`; this folder holds the Kotlin app. Android 8 or later, 64-bit.

**What it does:** downloads over many connections that pause, resume and go on after the app or the phone was stopped;
links shared from other apps; rules (only on Wi-Fi, only while charging), speed limits and connections; the relay with
its regions, strict mode and what it carried; a home screen widget and a Quick Settings tile; a tutorial for new users.
**Not on Android yet:** torrents, V2Ray, whole device, video sites (yt-dlp), pairing with the PC, night schedule.
Files go to `Download/Prism Relay`.

## Install

Open the latest run of the workflow [Android](https://github.com/NamasteIndia/prism-relay/actions/workflows/android.yml),
download `prism-relay-android` and unpack it. The APK is inside.

### Signing

Android only installs an update when it is signed with the same key as the installed app. An APK you signed yourself is
therefore refused ("App not installed", "signatures do not match") while one with another key is installed: **remove the
installed app first**. That also removes its list and settings; the downloaded files stay.

To sign it yourself, align it, then sign it with `apksigner`. `jarsigner` isn't enough: it only makes the oldest kind of
signature, which Android 11 and later refuse for this app.

```
zipalign -f -p 4 Prism-Relay-Android.apk signed.apk
apksigner sign --ks your.keystore signed.apk
```

Better: let GitHub sign every build with your key. Add these secrets to the repository (Settings › Secrets and variables ›
Actions): `ANDROID_KEYSTORE_BASE64` (the output of `base64 -w0 your.keystore`), `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS` and, when it differs, `ANDROID_KEY_PASSWORD`. Keep the keystore safe: without it no update installs
over the app. Until then builds are signed with a key the build machine made, which says nothing about who made them
and is lost when GitHub clears its cache.

## Build

The workflow "Android" builds the APK and uses it on emulators with `e2e/run.py`. To build it yourself: the Android SDK
with an NDK, Rust with the two targets, and `cargo install cargo-ndk`. Then, from the repository's root:

```
cargo ndk -t arm64-v8a -t x86_64 -P 26 -o android/app/src/main/jniLibs build -p prism-android --release
keytool -genkeypair -keystore android/app/test.keystore -alias test -storepass android -keypass android -keyalg RSA -validity 10000 -dname "CN=Test"
cd android && ./gradlew assembleRelease
```

## The browser

It is Android's WebView, the Chromium that Google updates with the phone. What pages load passes `Downloads.block` first:
Brave's `adblock` crate with EasyList and EasyPrivacy, which are downloaded from easylist.to with the first page and again
every four days; until then a few built-in hosts are blocked. Third-party cookies, tracking codes in links and pop-ups
have switches too. Pages load directly, **not through the relay**, and the browser keeps no history.

## How it works

- Kotlin asks the Rust side in JSON (`Native.call`, `Core::call`).
- Downloads run only between `run` and `hold`, which the job that keeps the app awake calls: a user-initiated data
  transfer job from Android 14 on, a foreground service before (`Transfer.kt`). When Android stops the job, for
  example without a network, the downloads wait and go on with its next start.
- A rule that isn't met (`waits_for` in `core.rs`) keeps a download waiting; when all wait for Wi-Fi, the job does too.
- The screens follow `app/src/design/tokens.css` and its icons. The workflow prints small screenshots in its log
  (`e2e/print_shots.py`).

Based on [Prism](https://github.com/FortoGraphy/prism-download-manager) by Jan Sechovec (@FortoGraphy).

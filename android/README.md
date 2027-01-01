# Prism Relay for Android (test version)

Downloads links through your Cloudflare Worker relay, and goes on with the screen off. The engine is the
Windows app's (`crates/prism-engine`); the list around it is `crates/prism-android`; this folder holds the
Kotlin app. Android 8 or later, 64-bit.

**What it does so far:** add a link or share one from another app, pause and resume, go on after the app or the
phone was stopped, relay settings with a check, strict mode. Files go to `Download/Prism Relay`.
**Not yet:** queue rules, regions, torrents, V2Ray, whole device, video sites.

## Build

The workflow "Android (test APK)" builds the APK (artifact `prism-relay-android-test`) and uses it on
emulators with `e2e/run.py`. To build it yourself: the Android SDK with an NDK, Rust with the two targets, and
`cargo install cargo-ndk`. Then, from the repository's root:

```
cargo ndk -t arm64-v8a -t x86_64 -P 26 -o android/app/src/main/jniLibs build -p prism-android --release
keytool -genkeypair -keystore android/app/test.keystore -alias test -storepass android -keypass android -keyalg RSA -validity 10000 -dname "CN=Test"
cd android && ./gradlew assembleRelease
```

## How it works

- Kotlin asks the Rust side in JSON (`Native.call`, `Core::call`).
- Downloads run only between `run` and `hold`, which the job that keeps the app awake calls: a user-initiated data
  transfer job from Android 14 on, a foreground service before (`Transfer.kt`). When Android stops the job, for
  example without a network, the downloads wait and go on with its next start.
- Test builds are signed with a key that only serves to install one over another. A release needs its own.

Based on [Prism](https://github.com/FortoGraphy/prism-download-manager) by Jan Sechovec (@FortoGraphy).

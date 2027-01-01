//! # prism-android
//!
//! What the Android app needs around the download engine: the list of downloads, kept in a file, and the
//! relay's settings. The Kotlin side (`android/`) talks to it in JSON through [`Core::call`].
//!
//! Downloads only run between `run` and `hold`: Android lets an app work in the background only
//! while it has a job or service with a notification, so that job decides when they may.

mod core;
mod device;
#[cfg(target_os = "android")]
mod jni_api;
mod relay;
mod shield;
mod store;
mod torrents;
// The Windows app's: reading server links, and the engine's configuration. prism-core itself doesn't build for Android.
#[allow(dead_code)]
#[path = "../../prism-core/src/v2ray.rs"]
mod v2ray;

pub use core::Core;
pub use relay::{RelayCheck, RelayState};
pub use store::{Item, Region, Settings, Status, Torrent, Wish};

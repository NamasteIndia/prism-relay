//! # prism-android
//!
//! What the Android app needs around the download engine: the list of downloads, kept in a file, and the
//! relay's settings. The Kotlin side (`android/`) talks to it in JSON through [`Core::call`].
//!
//! Downloads only run between `run` and `hold`: Android lets an app work in the background only
//! while it has a job or service with a notification, so that job decides when they may.

mod core;
#[cfg(target_os = "android")]
mod jni_api;
mod relay;
mod shield;
mod store;

pub use core::Core;
pub use relay::{RelayCheck, RelayState};
pub use store::{Item, Region, Settings, Status, Wish};

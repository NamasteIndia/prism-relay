//! What is kept between starts: the settings and the list, in one JSON file.

use std::io::Write;
use std::path::{Path, PathBuf};

use prism_engine::{RelayConfig, ResumeState};
use serde::{Deserialize, Serialize};

/// The app's settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Downloads go through the relay.
    pub relay_on: bool,
    /// The Worker's address.
    pub relay_url: String,
    /// The Worker's key. Never logged, and not part of [`crate::Core::state`].
    pub relay_key: String,
    /// Never connect directly when the relay can't carry a download.
    pub relay_strict: bool,
}

impl Settings {
    /// The relay for the engine, `None` while it is off or has no address.
    pub(crate) fn relay(&self) -> Option<RelayConfig> {
        (self.relay_on && !self.relay_url.trim().is_empty()).then(|| RelayConfig {
            url: self.relay_url.trim().into(),
            key: self.relay_key.trim().into(),
            exclude: Vec::new(),
            strict: self.relay_strict,
        })
    }
}

/// Where a download stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Starts as soon as downloads may run and a place is free.
    Waiting,
    /// Running now.
    Running,
    /// Paused by the user.
    Paused,
    /// Finished.
    Done,
    /// Stopped with an error.
    Failed,
}

/// One download of the list.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Identifier.
    pub id: String,
    /// The link.
    pub url: String,
    /// The file's name; from the link until the server told it.
    pub name: String,
    /// Where it stands.
    pub status: Status,
    /// Bytes on disk.
    #[serde(default)]
    pub downloaded: u64,
    /// Size, once known.
    #[serde(default)]
    pub total: Option<u64>,
    /// The finished file.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Why it failed, for the user.
    #[serde(default)]
    pub error: Option<String>,
    /// Carried by the relay in its last run.
    #[serde(default)]
    pub relayed: bool,
    /// The Cloudflare data centre that fetched it ("FRA").
    #[serde(default)]
    pub colo: Option<String>,
    /// What the engine needs to go on.
    #[serde(default)]
    pub resume: Option<ResumeState>,
}

/// The file's content.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Saved {
    pub settings: Settings,
    pub items: Vec<Item>,
}

impl Saved {
    /// Reads the file. A download that was running when the app ended waits to go on.
    pub(crate) fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read(path) else {
            return Self::default();
        };
        let mut saved: Self = serde_json::from_slice(&text).unwrap_or_else(|e| {
            tracing::error!("the saved list can't be read: {e}");
            // Kept, so that it isn't lost to the next save.
            let _ = std::fs::rename(path, path.with_extension("broken"));
            Self::default()
        });
        for i in &mut saved.items {
            if i.status == Status::Running {
                i.status = Status::Waiting;
            }
        }
        saved
    }

    /// Replaces the file in one step, so that a crash leaves the old one or the new one.
    pub(crate) fn save(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec(self)?)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    }
}

//! What is kept between starts: the settings and the list, in one JSON file.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use prism_engine::{RelayConfig, ResumeState};
use serde::{Deserialize, Serialize};

/// The app's settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Copies of the Worker that run in one region each.
    pub relay_regions: Vec<Region>,
    /// The one in use; empty = the main Worker, near the user.
    pub relay_region: String,
    /// Connections per download; 0 = the engine's default.
    pub connections: u8,
    /// Bytes per second for everything together; 0 = no limit.
    pub speed_limit: u64,
    /// Downloads wait for a network without a data limit.
    pub wifi_only: bool,
    /// Downloads wait for the charger.
    pub charging_only: bool,
    /// Downloads wait for the night.
    pub night_only: bool,
    /// When the night begins and ends, in minutes since midnight. The Kotlin side looks at the clock.
    pub night_from: u16,
    /// See [`Self::night_from`].
    pub night_to: u16,
    /// The days on which a night may begin, from Monday in the lowest bit.
    pub night_days: u8,
    /// Finished torrents are shared, on a network without a data limit.
    pub share: bool,
    /// How much of a torrent's size is given back, in percent.
    pub share_percent: u32,
    /// Torrents connect to their peers through the relay. Experimental.
    pub torrent_relay: bool,
    /// Links of V2Ray servers. They hold passwords: never logged, and not part of [`crate::Core::state`].
    pub servers: Vec<String>,
    /// The one in use.
    pub server: usize,
    /// While the server can't be reached, nothing connects around it.
    pub kill_switch: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            relay_on: false,
            relay_url: String::new(),
            relay_key: String::new(),
            relay_strict: false,
            relay_regions: Vec::new(),
            relay_region: String::new(),
            connections: 0,
            speed_limit: 0,
            wifi_only: false,
            charging_only: false,
            night_only: false,
            night_from: 60,
            night_to: 7 * 60,
            night_days: 0x7f,
            share: false,
            share_percent: 150,
            torrent_relay: false,
            servers: Vec::new(),
            server: 0,
            kill_switch: true,
        }
    }
}

/// A region's copy of the Worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
    /// Its name, as in relay/wrangler.toml.
    pub id: String,
    /// Its address.
    pub url: String,
}

impl Settings {
    /// The address of the Worker in use: the chosen region's, else the main one's.
    pub fn relay_address(&self) -> &str {
        self.relay_regions
            .iter()
            .find(|r| r.id == self.relay_region && !r.url.trim().is_empty())
            .map_or(self.relay_url.as_str(), |r| r.url.as_str())
            .trim()
    }

    /// The relay for the engine, `None` while it is off or has no address.
    pub(crate) fn relay(&self) -> Option<RelayConfig> {
        let url = self.relay_address();
        (self.relay_on && !url.is_empty()).then(|| RelayConfig {
            url: url.into(),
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
    /// A finished torrent that other people still get parts from.
    Sharing,
}

/// What is known of a torrent.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Torrent {
    /// Its info-hash, once its metadata is there.
    pub hash: Option<String>,
    /// A `.torrent` file that was opened from the phone.
    pub file: Option<PathBuf>,
    /// Its files' paths in the download folder.
    pub files: Vec<PathBuf>,
    /// Bytes given to others.
    pub uploaded: u64,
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
    /// The relay region of its last run; empty = the main Worker.
    #[serde(default)]
    pub region: String,
    /// What the engine needs to go on.
    #[serde(default)]
    pub resume: Option<ResumeState>,
    /// For a torrent.
    #[serde(default)]
    pub torrent: Option<Torrent>,
    /// How the user wants it.
    #[serde(default, flatten)]
    pub wish: Wish,
}

/// What was chosen in the New download sheet, and what the built-in browser knows of the link.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wish {
    /// Not through the relay.
    pub direct: bool,
    /// Only on a network without a data limit.
    pub item_wifi_only: bool,
    /// Only at night.
    pub item_night_only: bool,
    /// Connections; 0 = as in the settings.
    pub item_connections: u8,
    /// Bytes per second; 0 = no limit of its own.
    pub limit: u64,
    /// The site's cookies. Like the next two never part of [`crate::Core::state`].
    pub cookies: Option<String>,
    /// The page the link was on.
    pub referer: Option<String>,
    /// The browser's name, which some sites compare with the cookies.
    pub user_agent: Option<String>,
}

impl Item {
    /// A video or sound stream of many pieces (HLS, DASH) instead of one file.
    pub(crate) fn is_stream(&self) -> bool {
        let path = self.url.split(['?', '#']).next().unwrap_or_default();
        let path = path.to_ascii_lowercase();
        path.ends_with(".m3u8") || path.ends_with(".mpd")
    }
}

/// The file's content.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Saved {
    pub settings: Settings,
    pub items: Vec<Item>,
    /// Bytes the relay carried, by hour since 1970.
    pub carried: BTreeMap<u64, u64>,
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

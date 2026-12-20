//! Domain types shared by storage, the manager and the UI (serialized camelCase).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Milliseconds since the Unix epoch.
pub type Timestamp = i64;

pub fn now_ms() -> Timestamp {
    chrono::Utc::now().timestamp_millis()
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    #[default]
    Http,
    Ftp,
    Hls,
    Dash,
    Video,
    Torrent,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemKind::Http => "http",
            ItemKind::Ftp => "ftp",
            ItemKind::Hls => "hls",
            ItemKind::Dash => "dash",
            ItemKind::Video => "video",
            ItemKind::Torrent => "torrent",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "ftp" => ItemKind::Ftp,
            "hls" => ItemKind::Hls,
            "dash" => ItemKind::Dash,
            "video" => ItemKind::Video,
            "torrent" => ItemKind::Torrent,
            _ => ItemKind::Http,
        }
    }

    /// Guess the job kind from a URL.
    pub fn from_url(url: &str) -> Self {
        let lower = url.to_ascii_lowercase();
        let path = lower.split(['?', '#']).next().unwrap_or("");
        if lower.starts_with("magnet:") || path.ends_with(".torrent") {
            ItemKind::Torrent
        } else if lower.starts_with("ftp://") || lower.starts_with("ftps://") {
            ItemKind::Ftp
        } else if path.ends_with(".m3u8") {
            ItemKind::Hls
        } else if path.ends_with(".mpd") {
            ItemKind::Dash
        } else {
            ItemKind::Http
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Added but not started ("Download later").
    #[default]
    Idle,
    /// Waiting for a free slot in its queue.
    Queued,
    Connecting,
    Downloading,
    Retrying,
    Paused,
    /// Post-processing: muxing, verifying checksum, antivirus scan.
    Processing,
    Completed,
    Failed,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Idle => "idle",
            Status::Queued => "queued",
            Status::Connecting => "connecting",
            Status::Downloading => "downloading",
            Status::Retrying => "retrying",
            Status::Paused => "paused",
            Status::Processing => "processing",
            Status::Completed => "completed",
            Status::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "queued" => Status::Queued,
            "connecting" => Status::Connecting,
            "downloading" => Status::Downloading,
            "retrying" => Status::Retrying,
            "paused" => Status::Paused,
            "processing" => Status::Processing,
            "completed" => Status::Completed,
            "failed" => Status::Failed,
            _ => Status::Idle,
        }
    }

    /// A job is running (holds a queue slot).
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Status::Connecting | Status::Downloading | Status::Retrying | Status::Processing
        )
    }

    pub fn is_finished(self) -> bool {
        self == Status::Completed
    }
}

/// One entry of the download list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DownloadItem {
    pub id: String,
    pub kind: ItemKind,
    pub url: String,
    pub final_url: Option<String>,
    pub file_name: String,
    pub save_dir: PathBuf,
    pub size: Option<u64>,
    pub downloaded: u64,
    pub status: Status,
    pub error: Option<String>,
    pub category: String,
    pub queue_id: Option<String>,
    pub description: String,
    pub referer: Option<String>,
    pub added_at: Timestamp,
    pub last_try_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub resumable: Option<bool>,
    pub connections: u8,
    /// Per-download limit in bytes/s (0 = none).
    pub speed_limit: u64,
    /// Expected checksum as `algo:hex`.
    pub checksum: Option<String>,
    pub trashed: bool,
    /// Order inside its queue.
    pub position: i64,
    pub mirrors: Vec<String>,
    pub grabber_project: Option<String>,
    /// Serialized `prism_engine::DownloadRequest` (or video/torrent job spec).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<serde_json::Value>,
    /// Serialized engine resume state (never sent to the UI).
    #[serde(skip)]
    pub resume: Option<serde_json::Value>,
    /// Video job details (title, thumbnail, chosen format) for UI display.
    pub media: Option<MediaInfo>,
    /// Kept in the list: "Remove completed" leaves it (#217).
    #[serde(default)]
    pub pinned: bool,
    /// The server that answered: its address and country, for the flag in the details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ServerInfo>,
}

/// Where a download comes from, as its first answer showed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    /// The address that answered (the proxy's when `via_proxy`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    /// Two-letter country code of `ip`, from the bundled DB-IP database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// A proxy or the Cloudflare relay carried the request, so `ip` is not the file server's.
    #[serde(default)]
    pub via_proxy: bool,
    /// Through the relay: the Cloudflare data centre (airport code) that fetched the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_colo: Option<String>,
    /// Host name of the address the file came from (after redirects).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

impl ServerInfo {
    /// For the connection log: "du1.devuploads.com answered from 1.2.3.4 (IN)", or which relay
    /// or proxy carried it.
    pub fn describe(&self) -> String {
        let host = self.host.as_deref().unwrap_or("the server");
        let ip = self.ip.as_deref().unwrap_or("an unknown address");
        match (&self.relay_colo, self.via_proxy) {
            (Some(colo), _) => format!("{host}, fetched by the Cloudflare relay ({colo})"),
            (None, true) => format!("{host}, through a proxy at {ip}"),
            (None, false) => match &self.country {
                Some(cc) => format!("{host} answered from {ip} ({cc})"),
                None => format!("{host} answered from {ip}"),
            },
        }
    }

    /// From the engine's first answer; looks the country up on this computer.
    pub fn from_probe(p: &prism_engine::ProbeInfo) -> Option<Self> {
        let host = p.final_url.host_str().map(str::to_owned);
        if p.server_ip.is_none() && p.relay_colo.is_none() {
            return None;
        }
        Some(Self {
            ip: p.server_ip.map(|ip| ip.to_string()),
            country: if p.via_proxy {
                None
            } else {
                p.server_ip.and_then(crate::geo::country)
            },
            via_proxy: p.via_proxy,
            relay_colo: p.relay_colo.clone(),
            host,
        })
    }
}

impl DownloadItem {
    pub fn path(&self) -> PathBuf {
        self.save_dir.join(&self.file_name)
    }
}

/// Extra info for video/stream items shown in the UI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub title: Option<String>,
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
    pub quality: Option<String>,
    pub site: Option<String>,
    pub page_url: Option<String>,
    /// 1-based position in the playlist it was picked from.
    pub playlist_index: Option<u32>,
    /// Only this part of the video is downloaded.
    pub section: Option<prism_video::Section>,
}

/// Live, non-persisted progress of a running item (sent ~4×/s to the UI).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub id: String,
    pub status: Status,
    pub downloaded: u64,
    pub size: Option<u64>,
    pub speed: u64,
    pub eta_secs: Option<u64>,
    pub connections: u32,
    /// Human-readable detail: "Muxing", "Retrying in 4 s", ...
    pub detail: Option<String>,
    /// Share done (0–1) when the size isn't known until the end (a part of a video, cut by
    /// ffmpeg): the bar follows it instead of `downloaded / size`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fraction: Option<f64>,
}

/// Segment layout for the details window visualization.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SegmentInfo {
    pub start: u64,
    pub pos: u64,
    pub end: u64,
    pub speed: u64,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub extensions: Vec<String>,
    /// Absolute folder; `None` → `<default dir>/<name>` (or default dir when category folders are off).
    pub save_dir: Option<PathBuf>,
    pub builtin: bool,
    pub position: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    pub id: String,
    pub name: String,
    pub max_concurrent: u32,
    /// Bytes/s (0 = unlimited).
    pub speed_limit: u64,
    pub position: i64,
    pub builtin: bool,
    pub schedule: Schedule,
    /// Whether the queue is currently processing (started by user or schedule).
    pub running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Schedule {
    pub enabled: bool,
    /// "HH:MM" local time.
    pub start_time: Option<String>,
    pub stop_time: Option<String>,
    /// ISO weekdays 1 = Monday … 7 = Sunday. Empty = every day.
    pub days: Vec<u8>,
    /// Run once on `date` ("YYYY-MM-DD") instead of repeating.
    pub once_date: Option<String>,
    /// Re-check failed items when the queue starts.
    pub retry_failed: bool,
    pub on_complete: PostAction,
    /// Wake the computer from sleep to start (where supported).
    pub wake: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum PostAction {
    #[default]
    None,
    Exit,
    Sleep,
    Hibernate,
    Shutdown,
    Lock,
    Sound,
    Command(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GrabberProject {
    pub id: String,
    pub name: String,
    pub config: serde_json::Value,
    pub results: serde_json::Value,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

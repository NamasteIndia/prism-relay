//! The download manager: owns every item, runs jobs, enforces queues and schedules,
//! persists state and publishes [`CoreEvent`]s.
//!
//! Concurrency model: one `parking_lot::Mutex<State>` protects all mutable state and
//! is never held across an `.await`. Jobs run as independent tokio tasks and report
//! back through an outcome channel; a few periodic tasks drive progress events
//! (250 ms), resume checkpoints (2 s) and queue/schedule evaluation (1 s).

mod capture;
mod control;
mod grab;
mod jobs;
#[cfg(windows)]
mod killswitch;
mod limits;
mod peek;
mod queues;
mod relay;
mod sharing;
mod trackers;
#[cfg(windows)]
pub mod tunnel;
mod traffic;
mod usage;
mod v2ray;
mod warp;

pub(crate) use capture::wildcard;
pub use capture::{
    BatchDecision, CaptureDecision, NewItem, ONE_AT_A_TIME_QUEUE, StartMode, VideoDecision,
    VideoEntry,
};
pub use jobs::ItemDetails;
pub(crate) use jobs::{engine_config, http_preference, proxy_for};
pub use peek::{PeekProblem, ZipFile};
pub use relay::{RegionPing, RelayState, RelayStatus};
pub(crate) use sharing::StoredShare;
pub use sharing::{CreateTorrent, CreatedTorrent, TorrentContent};
pub use trackers::TrackerListStatus;
pub use usage::Speeds;
pub use v2ray::{V2rayState, V2rayStatus, Way};

use crate::categories;
use crate::db::Db;
use crate::events::*;
use crate::model::*;
use crate::paths;
use crate::settings::Settings;
use anyhow::{Context, Result, anyhow};
use jobs::{Job, JobOutcome};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};

/// Number of speed samples kept per item for the details graph (1 sample / 500 ms).
const SPEED_HISTORY: usize = 240;

pub struct CoreOptions {
    pub data_dir: PathBuf,
    /// Start the browser IPC server (disabled in tests).
    pub ipc: bool,
    pub clipboard: bool,
}

impl Default for CoreOptions {
    fn default() -> Self {
        Self {
            data_dir: paths::data_dir(),
            ipc: true,
            clipboard: true,
        }
    }
}

/// Everything the UI needs on startup.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub version: String,
    pub items: Vec<DownloadItem>,
    pub categories: Vec<Category>,
    pub queues: Vec<Queue>,
    pub settings: Settings,
    pub grabber_projects: Vec<GrabberProject>,
    pub data_dir: PathBuf,
    pub captures: Vec<CaptureInfo>,
    /// Torrents being shared, and the automatic speed limit, until their events come.
    pub sharing: Vec<SharedTorrent>,
    pub auto_limit: Option<crate::autolimit::AutoLimit>,
}

/// Fields the user may edit on an existing item (Properties dialog).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ItemPatch {
    pub file_name: Option<String>,
    pub save_dir: Option<PathBuf>,
    pub description: Option<String>,
    pub category: Option<String>,
    /// `Some(None)` removes the item from its queue.
    pub queue_id: Option<Option<String>>,
    /// New address ("Refresh download address").
    pub url: Option<String>,
    pub connections: Option<u8>,
    pub speed_limit: Option<u64>,
    pub checksum: Option<Option<String>>,
    pub username: Option<String>,
    pub password: Option<String>,
    /// Exclude this download from the Cloudflare relay (a running download restarts directly,
    /// keeping what it has).
    pub direct: Option<bool>,
}

/// What a queue's run did so far.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct QueueRun {
    /// At least one download completed.
    pub completed: bool,
    /// The latest thing to end a download was the user pausing it.
    pub paused: bool,
}

pub(crate) struct State {
    pub settings: Settings,
    pub items: HashMap<String, DownloadItem>,
    pub categories: Vec<Category>,
    pub queues: Vec<Queue>,
    pub jobs: HashMap<String, Job>,
    pub captures: HashMap<String, capture::PendingCapture>,
    pub batches: HashMap<String, BatchInfo>,
    pub videos: HashMap<String, VideoCapture>,
    /// Recent yt-dlp probes by page URL (the in-page menu probes, then picks a format).
    pub video_probes: HashMap<String, (std::time::Instant, serde_json::Value)>,
    pub grabbers: HashMap<String, crate::grabber::CancelFlag>,
    pub speed_history: HashMap<String, VecDeque<u64>>,
    /// Items whose row must be persisted at the next checkpoint.
    pub dirty: HashSet<String>,
    /// Queues that were running in the previous tick (to detect "queue finished").
    pub queue_was_busy: HashSet<String>,
    /// How each busy queue's run is going (for its finish action).
    pub queue_runs: HashMap<String, QueueRun>,
    /// Downloads being stopped to start again at once (see [`Core::when_stopped`]).
    pub restarting: HashSet<String>,
    pub last_schedule_tick: chrono::NaiveDateTime,
}

pub(crate) struct Inner {
    pub db: Db,
    pub state: Mutex<State>,
    pub events: broadcast::Sender<CoreEvent>,
    pub engine: prism_engine::Engine,
    pub video: prism_video::VideoService,
    pub torrent: tokio::sync::OnceCell<prism_torrent::TorrentEngine>,
    /// How the session reaches peers, set when it starts: `relay`, `v2ray`, `proxy` or `direct`.
    pub torrent_route: std::sync::OnceLock<&'static str>,
    /// Carries the peers' connections when that is `relay`.
    pub torrent_tunnel: Mutex<Option<prism_engine::TcpTunnel>>,
    /// The torrent session was shut down because torrents were turned off; it can't start again
    /// before the app restarts.
    pub torrent_stopped: std::sync::atomic::AtomicBool,
    pub queue_limiters: Mutex<HashMap<String, Arc<prism_engine::RateLimiter>>>,
    /// Held while queue admission counts free slots and starts items (see `admit`).
    pub admission: Mutex<()>,
    pub outcomes: mpsc::UnboundedSender<JobOutcome>,
    pub data_dir: PathBuf,
    pub ipc: Mutex<Option<crate::ipc::IpcServer>>,
    pub clipboard: Mutex<Option<crate::clipboard::ClipboardMonitor>>,
    pub post_action_cancel: Mutex<Option<tokio_util::sync::CancellationToken>>,
    /// Last time the browser extension talked to us (ms since epoch, 0 = never).
    pub ext_seen: std::sync::atomic::AtomicI64,
    /// ffmpeg resolved by the video service (managed or system), for the engine's remuxer.
    pub ffmpeg_path: Mutex<Option<PathBuf>>,
    /// One `probe_video` per page at a time: a second request waits for the first's result.
    pub probe_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Version the browser extension reported in its last hello, and how the browser installed
    /// it (`management.getSelf().installType`, sent since 1.0.7); kept across restarts in
    /// `extension-version` (version, then install type on a second line).
    pub ext_version: Mutex<Option<String>>,
    /// The browser whose extension last said hello in this run.
    pub ext_browser: Mutex<Option<String>>,
    pub ext_install_type: Mutex<Option<String>>,
    /// The Tools' jobs (convert, make smaller, ZIP).
    pub media: crate::media::MediaJobs,
    /// Torrents kept in the session to share them, by info hash.
    pub sharing: Mutex<HashMap<String, sharing::Share>>,
    /// Bytes uploaded to other people ever (Settings › Torrents).
    pub seeded: std::sync::atomic::AtomicU64,
    /// The torrent being created, to stop it.
    pub creating_torrent: Mutex<Option<tokio_util::sync::CancellationToken>>,
    /// Trackers from the lists in Settings.
    pub trackers: Mutex<trackers::TrackerCache>,
    /// One update of those lists at a time.
    pub trackers_updating: tokio::sync::Mutex<()>,
    /// The automatic slowdown's limit in force.
    pub auto_limit: Mutex<Option<crate::autolimit::AutoLimit>>,
    /// The last minute's total speeds, for the graphs.
    pub speeds: Mutex<usage::Speeds>,
    pub usage: Mutex<crate::usage::Meter>,
    pub traffic: Mutex<crate::traffic::Meter>,
    /// What the last look at the Cloudflare Worker relay found.
    pub relay: Mutex<relay::Watch>,
    pub relay_pings: Mutex<relay::RegionPings>,
    pub v2ray: v2ray::Runner,
}

/// Cheap, cloneable handle to the application core.
#[derive(Clone)]
pub struct Core(pub(crate) Arc<Inner>);

impl Core {
    /// Open storage, restore state and start background services.
    pub async fn start(opts: CoreOptions) -> Result<Self> {
        crate::rt::init();
        std::fs::create_dir_all(&opts.data_dir).context("create data dir")?;
        std::fs::create_dir_all(opts.data_dir.join("logs")).ok();
        let db = Db::open(&opts.data_dir.join("prism.db")).context("open database")?;
        restrict_permissions(&opts.data_dir);

        let mut settings: Settings = db
            .get_setting("settings")?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if db.get_setting("connectionsRaised")?.is_none() {
            let before = settings.downloads.default_connections;
            settings.downloads.raise_old_default();
            if settings.downloads.default_connections != before {
                db.set_setting("settings", &serde_json::to_string(&settings)?)?;
            }
            db.set_setting("connectionsRaised", "1")?;
        }

        let mut categories = db.categories()?;
        if categories.is_empty() {
            for c in categories::builtin_categories() {
                db.upsert_category(&c)?;
            }
            categories = db.categories()?;
        }
        let mut queues = db.queues()?;
        if queues.is_empty() {
            let main = Queue {
                id: "main".into(),
                name: "Main queue".into(),
                max_concurrent: 3,
                builtin: true,
                ..Default::default()
            };
            db.upsert_queue(&main)?;
            queues = vec![main];
        }

        let mut items: HashMap<String, DownloadItem> = HashMap::new();
        // What was running when the app died, to start again with "Continue downloads" (#213).
        let mut interrupted: Vec<(String, bool)> = Vec::new();
        for mut item in db.downloads()? {
            // Anything that was running when the app died is resumable from its checkpoint.
            if item.status.is_active() || item.status == Status::Queued {
                if !item.trashed {
                    interrupted.push((item.id.clone(), item.status == Status::Queued));
                }
                item.status = Status::Paused;
                db.upsert_download(&item)?;
            }
            items.insert(item.id.clone(), item);
        }

        let engine = prism_engine::Engine::new(jobs::engine_config(&settings));
        let video = prism_video::VideoService::new(
            opts.data_dir.join("tools"),
            jobs::video_options(&settings),
        );
        let (outcome_tx, outcome_rx) = mpsc::unbounded_channel();
        let (events, _) = broadcast::channel(1024);
        let ext_seen =
            std::fs::read_to_string(opts.data_dir.join("extension-version")).unwrap_or_default();
        let mut ext_seen = ext_seen
            .lines()
            .map(|l| Some(l.trim().to_string()).filter(|l| !l.is_empty()));
        let (ext_version, ext_install_type) =
            (ext_seen.next().flatten(), ext_seen.next().flatten());

        let state = State {
            settings,
            items,
            categories,
            queues,
            jobs: HashMap::new(),
            captures: HashMap::new(),
            batches: HashMap::new(),
            videos: HashMap::new(),
            video_probes: HashMap::new(),
            grabbers: HashMap::new(),
            speed_history: HashMap::new(),
            dirty: HashSet::new(),
            queue_was_busy: HashSet::new(),
            queue_runs: HashMap::new(),
            restarting: HashSet::new(),
            last_schedule_tick: chrono::Local::now().naive_local(),
        };
        let core = Core(Arc::new(Inner {
            db,
            state: Mutex::new(state),
            events,
            engine,
            video,
            torrent: tokio::sync::OnceCell::new(),
            torrent_route: Default::default(),
            torrent_tunnel: Default::default(),
            torrent_stopped: Default::default(),
            queue_limiters: Mutex::new(HashMap::new()),
            admission: Mutex::new(()),
            outcomes: outcome_tx,
            data_dir: opts.data_dir.clone(),
            ipc: Mutex::new(None),
            clipboard: Mutex::new(None),
            post_action_cancel: Mutex::new(None),
            ext_seen: std::sync::atomic::AtomicI64::new(
                std::fs::read_to_string(opts.data_dir.join("extension-seen"))
                    .ok()
                    .and_then(|t| t.trim().parse().ok())
                    .unwrap_or(0),
            ),
            ffmpeg_path: Mutex::new(None),
            probe_locks: Mutex::new(HashMap::new()),
            ext_version: Mutex::new(ext_version),
            ext_browser: Mutex::new(None),
            ext_install_type: Mutex::new(ext_install_type),
            media: Default::default(),
            sharing: Default::default(),
            seeded: Default::default(),
            creating_torrent: Default::default(),
            trackers: Mutex::new(trackers::TrackerCache::load(&opts.data_dir)),
            trackers_updating: Default::default(),
            auto_limit: Default::default(),
            speeds: Default::default(),
            usage: Default::default(),
            traffic: Default::default(),
            relay: Default::default(),
            relay_pings: Default::default(),
            v2ray: v2ray::Runner::new(&opts.data_dir),
        }));
        core.apply_runtime_settings();
        core.spawn_background(outcome_rx);
        core.spawn_v2ray();

        if opts.ipc {
            let handler: Arc<dyn crate::ipc::IpcHandler> = Arc::new(core.clone());
            match crate::ipc::IpcServer::start(
                handler,
                &opts.data_dir.join("ipc.json"),
                crate::APP_VERSION,
            )
            .await
            {
                Ok(server) => *core.0.ipc.lock() = Some(server),
                Err(e) => tracing::error!("browser IPC unavailable: {e}"),
            }
        }
        if opts.clipboard {
            core.start_clipboard_monitor();
        }
        let shares = core.load_shares();
        // Torrents that were active need the session; start it lazily in the background.
        let torrents_listed = core
            .0
            .state
            .lock()
            .items
            .values()
            .filter(|i| i.kind == ItemKind::Torrent && !i.trashed)
            .count();
        if torrents_listed > 0 && !core.settings().connection.torrents_enabled {
            tracing::info!(
                "connection: torrents are off in Settings, so the torrent session doesn't start ({torrents_listed} torrents in the list)"
            );
        } else if torrents_listed > 0 || shares > 0 {
            tracing::info!(
                "connection: starting the torrent session for the {torrents_listed} torrents in the list ({shares} shared)"
            );
            let c = core.clone();
            tokio::spawn(async move {
                if let Err(e) = c.torrent_engine().await {
                    tracing::warn!("torrent session failed to start: {e:#}");
                }
            });
        }
        // After an in-app update: continue what was running before the restart.
        core.resume_after_restart();
        // Closed with downloads running and "Continue downloads when Prism Relay starts" on (#213).
        if core.settings().downloads.continue_on_start {
            core.continue_items(interrupted);
        }
        // HLS/DASH need ffmpeg to join video and audio: find it now, not only after an update.
        let c = core.clone();
        tokio::spawn(async move { c.sync_ffmpeg_path().await });
        let c = core.clone();
        tokio::spawn(async move { c.remove_deleted_files().await });
        // "Remove finished downloads from the list after…" (#224): a minute after start (the
        // window and the list come first), then every hour. Changing the setting runs it at once.
        let weak = Arc::downgrade(&core.0);
        tokio::spawn(async move {
            let mut wait = Duration::from_secs(60);
            loop {
                tokio::time::sleep(wait).await;
                let Some(inner) = weak.upgrade() else { break };
                Core(inner).remove_old_finished().await;
                wait = Duration::from_secs(3600);
            }
        });
        Ok(core)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.0.events.subscribe()
    }

    pub(crate) fn emit(&self, event: CoreEvent) {
        let _ = self.0.events.send(event);
    }

    pub fn data_dir(&self) -> &Path {
        &self.0.data_dir
    }

    /// When the browser extension last contacted the app (ms since epoch).
    pub fn extension_last_seen(&self) -> Option<i64> {
        let v = self.0.ext_seen.load(std::sync::atomic::Ordering::Relaxed);
        (v > 0).then_some(v)
    }

    /// Version of the browser extension that last said hello.
    pub fn extension_version(&self) -> Option<String> {
        self.0.ext_version.lock().clone()
    }

    /// The browser the extension that last said hello runs in ("chrome", "firefox"...).
    pub fn extension_browser(&self) -> Option<String> {
        self.0.ext_browser.lock().clone()
    }

    /// How the browser installed the extension that last said hello: "development" (loaded
    /// unpacked), "normal" (from a store), "admin" (by policy)... `None` before 1.0.7.
    pub fn extension_install_type(&self) -> Option<String> {
        self.0.ext_install_type.lock().clone()
    }

    /// The browser runs an extension older than the one this app ships: browsers don't reload
    /// an unpacked extension's files by themselves after an update. One installed from a store
    /// or by policy is updated by the browser (and may well lag behind the app for a while).
    pub fn extension_outdated(&self) -> bool {
        let managed = matches!(
            self.extension_install_type().as_deref(),
            Some("normal" | "admin")
        );
        !managed
            && self
                .extension_version()
                .is_some_and(|v| capture::version_older(&v, crate::APP_VERSION))
    }

    pub fn ipc_port(&self) -> Option<u16> {
        self.0.ipc.lock().as_ref().map(|s| s.info.port)
    }

    pub fn bootstrap(&self) -> Bootstrap {
        let sharing = self.shared_torrents();
        let st = self.0.state.lock();
        let mut items: Vec<DownloadItem> = st.items.values().cloned().collect();
        items.sort_by_key(|i| i.added_at);
        Bootstrap {
            version: crate::APP_VERSION.into(),
            items,
            categories: st.categories.clone(),
            queues: st.queues.clone(),
            settings: st.settings.clone(),
            grabber_projects: self.0.db.grabber_projects().unwrap_or_default(),
            data_dir: self.0.data_dir.clone(),
            captures: st.captures.values().map(|c| c.info.clone()).collect(),
            sharing,
            auto_limit: self.auto_limit(),
        }
    }

    pub fn settings(&self) -> Settings {
        self.0.state.lock().settings.clone()
    }

    /// Number of running jobs.
    pub fn active_count(&self) -> usize {
        self.0.state.lock().jobs.len()
    }

    pub fn item(&self, id: &str) -> Option<DownloadItem> {
        self.0.state.lock().items.get(id).cloned()
    }

    // ----- settings -----------------------------------------------------------------------

    pub fn update_settings(&self, patch: &serde_json::Value) -> Result<Settings> {
        let before = self.settings().connection;
        let settings = {
            let mut st = self.0.state.lock();
            let mut s = st.settings.clone();
            s.apply_patch(patch).context("invalid settings")?;
            st.settings = s.clone();
            s
        };
        self.0
            .db
            .set_setting("settings", &serde_json::to_string(&settings)?)?;
        self.apply_runtime_settings();
        if before.torrents_enabled && !settings.connection.torrents_enabled {
            self.stop_torrents();
        }
        self.tracker_settings_changed(&before, &settings.connection);
        self.emit(CoreEvent::SettingsChanged(Box::new(settings.clone())));
        Ok(settings)
    }

    pub fn replace_settings(&self, settings: Settings) -> Result<Settings> {
        let value = serde_json::to_value(&settings)?;
        self.update_settings(&value)
    }

    /// Push settings that affect running components (limiters, engine, clipboard, video).
    fn apply_runtime_settings(&self) {
        let s = self.settings();
        self.push_speed_limit();
        self.apply_engine_config();
        self.0.video.set_options(jobs::video_options(&s));
        if let Some(t) = self.0.torrent.get() {
            t.set_extra_trackers(self.trackers_to_add(&s.connection));
        }
        self.switch_torrent_relay(&s);
        self.0.v2ray.settings_changed();
    }

    /// Another relay region (or key) counts for running torrents at once: their connections
    /// through the Worker before are closed and opened again through the new one.
    fn switch_torrent_relay(&self, s: &Settings) {
        let Some(relay) = jobs::torrent_relay(s) else {
            return;
        };
        if let Some(tunnel) = &*self.0.torrent_tunnel.lock() {
            match tunnel.switch(&relay) {
                Ok(true) => tracing::info!("connection: torrents moved to another relay Worker"),
                Ok(false) => {}
                Err(e) => tracing::warn!("torrents stay on the relay before: {e}"),
            }
        }
    }

    pub fn toggle_speed_limiter(&self) -> Result<bool> {
        let on = !self.settings().downloads.speed_limiter_enabled;
        self.update_settings(&serde_json::json!({"downloads": {"speedLimiterEnabled": on}}))?;
        Ok(on)
    }

    // ----- item mutation helpers -------------------------------------------------------------

    /// Mutate an item, persist it and broadcast the change.
    pub(crate) fn with_item<R>(
        &self,
        id: &str,
        f: impl FnOnce(&mut DownloadItem) -> R,
    ) -> Option<R> {
        let (r, item) = {
            let mut st = self.0.state.lock();
            let item = st.items.get_mut(id)?;
            let r = f(item);
            (r, item.clone())
        };
        if let Err(e) = self.0.db.upsert_download(&item) {
            tracing::error!("persist {id}: {e}");
        }
        self.emit(CoreEvent::ItemUpdated(item));
        Some(r)
    }

    pub(crate) fn insert_items(&self, new_items: Vec<DownloadItem>) -> Result<()> {
        if new_items.is_empty() {
            return Ok(());
        }
        self.0.db.upsert_downloads(&new_items)?;
        {
            let mut st = self.0.state.lock();
            for item in &new_items {
                st.items.insert(item.id.clone(), item.clone());
            }
        }
        self.emit(CoreEvent::ItemsAdded(new_items));
        Ok(())
    }

    /// Next free position at the end of a queue.
    pub(crate) fn next_position(&self, queue_id: Option<&str>) -> i64 {
        let st = self.0.state.lock();
        st.items
            .values()
            .filter(|i| i.queue_id.as_deref() == queue_id)
            .map(|i| i.position)
            .max()
            .unwrap_or(0)
            + 1
    }

    /// "Move to folder…" for several downloads at once (#163): finished files move on disk, and
    /// downloads not started yet just get the new folder. Running, partly downloaded and torrent
    /// downloads stay where they are (their partial files and seeding are tied to the folder).
    /// Returns how many moved and how many stayed.
    pub fn move_to_folder(&self, ids: &[String], dir: &Path) -> (usize, usize) {
        let (mut moved, mut kept) = (0, 0);
        for id in ids {
            let Some(item) = self.item(id) else { continue };
            if item.save_dir == dir {
                moved += 1;
                continue;
            }
            let running = self.0.state.lock().jobs.contains_key(id);
            let untouched = item.downloaded == 0 && item.resume.is_none();
            let movable = !running
                && item.kind != ItemKind::Torrent
                && !item.trashed
                && (item.status == Status::Completed || (untouched && !item.status.is_active()));
            if !movable {
                kept += 1;
                continue;
            }
            let patch = ItemPatch {
                save_dir: Some(dir.to_path_buf()),
                ..Default::default()
            };
            match self.update_item(id, patch) {
                Ok(_) => moved += 1,
                Err(e) => {
                    tracing::warn!("move {id} to {}: {e:#}", dir.display());
                    kept += 1;
                }
            }
        }
        (moved, kept)
    }

    pub fn update_item(&self, id: &str, patch: ItemPatch) -> Result<DownloadItem> {
        let _rt = crate::rt::enter();
        let running = self.0.state.lock().jobs.contains_key(id);
        if running && (patch.file_name.is_some() || patch.save_dir.is_some()) {
            return Err(anyhow!("Pause the download before renaming or moving it"));
        }
        let current = self.item(id).ok_or_else(|| anyhow!("unknown item"))?;
        if (patch.file_name.is_some() || patch.save_dir.is_some()) && self.shares_item(id) {
            return Err(anyhow!(
                "Stop sharing the torrent before renaming or moving it"
            ));
        }
        // Moving/renaming a finished file moves it on disk too.
        if current.status == Status::Completed
            && (patch.file_name.is_some() || patch.save_dir.is_some())
        {
            let from = current.path();
            let to_dir = patch.save_dir.clone().unwrap_or(current.save_dir.clone());
            let to_name = patch.file_name.clone().unwrap_or(current.file_name.clone());
            let to = to_dir.join(sanitize_name(&to_name));
            if from.exists() && from != to {
                std::fs::create_dir_all(&to_dir)?;
                move_file(&from, &to)?;
            }
        }
        let limit = patch.speed_limit;
        let connections = patch.connections;
        let direct_changed = patch
            .direct
            .is_some_and(|d| d != jobs::request_direct(&current));
        let updated = self
            .with_item(id, |item| {
                if let Some(v) = patch.file_name {
                    item.file_name = sanitize_name(&v);
                }
                if let Some(v) = patch.save_dir {
                    item.save_dir = v;
                }
                if let Some(v) = patch.description {
                    item.description = v;
                }
                if let Some(v) = patch.category {
                    item.category = v;
                }
                if let Some(v) = patch.queue_id {
                    item.queue_id = v;
                }
                if let Some(v) = patch.connections {
                    item.connections = v.clamp(1, 32);
                }
                if let Some(v) = patch.speed_limit {
                    item.speed_limit = v;
                }
                if let Some(v) = patch.checksum {
                    item.checksum = v.filter(|s| !s.trim().is_empty());
                }
                if let Some(url) = patch.url {
                    item.url = url.clone();
                    item.final_url = None;
                    jobs::set_request_url(item, &url);
                }
                if let Some(d) = patch.direct {
                    jobs::set_request_direct(item, d);
                }
                if patch.username.is_some() || patch.password.is_some() {
                    jobs::set_request_auth(
                        item,
                        patch.username.unwrap_or_default(),
                        patch.password.unwrap_or_default(),
                    );
                }
                item.clone()
            })
            .ok_or_else(|| anyhow!("unknown item"))?;
        // A running download picks up "direct" by restarting: it resumes where it is.
        if direct_changed && running {
            self.restart_job(id);
        }
        // Live adjustments of a running job.
        let st = self.0.state.lock();
        if let Some(job) = st.jobs.get(id) {
            if let Some(l) = limit {
                job.set_speed_limit(l);
            }
            if let Some(c) = connections {
                job.set_connections(c);
            }
            if let Some(url) = updated
                .url
                .parse()
                .ok()
                .filter(|_| updated.final_url.is_none())
            {
                job.change_url(url);
            }
        }
        Ok(updated)
    }

    // ----- start / pause / delete --------------------------------------------------------------

    /// Start items immediately (bypassing queue limits), like IDM's "Resume". With a limit of
    /// downloads at once (Settings › Downloads) those past it wait as queued, and `admit`
    /// starts them as slots free up (#112).
    pub fn start_items(&self, ids: &[String]) {
        let _rt = crate::rt::enter();
        let limit = self.settings().downloads.max_simultaneous as usize;
        for id in ids {
            if limit > 0 && self.running_count() >= limit {
                let wait = self.item(id).is_some_and(|i| {
                    !i.trashed
                        && !i.status.is_active()
                        && !matches!(i.status, Status::Completed | Status::Queued)
                });
                if wait {
                    self.with_item(id, |i| {
                        i.status = Status::Queued;
                        i.error = None;
                    });
                }
                continue;
            }
            if let Err(e) = self.start_item(id) {
                tracing::warn!("start {id}: {e:#}");
                self.with_item(id, |i| {
                    i.status = Status::Failed;
                    i.error = Some(format!("{e:#}"));
                });
            }
        }
    }

    /// Downloads running now (each holds a slot of the limit of downloads at once).
    pub(crate) fn running_count(&self) -> usize {
        let st = self.0.state.lock();
        st.items
            .values()
            .filter(|i| i.status.is_active() || st.jobs.contains_key(&i.id))
            .count()
    }

    pub(crate) fn start_item(&self, id: &str) -> Result<()> {
        let item = {
            let st = self.0.state.lock();
            if st.jobs.contains_key(id) {
                return Ok(());
            }
            st.items
                .get(id)
                .cloned()
                .ok_or_else(|| anyhow!("unknown item"))?
        };
        if item.trashed || item.status == Status::Completed {
            return Ok(());
        }
        self.with_item(id, |i| {
            i.status = Status::Connecting;
            i.error = None;
            i.last_try_at = Some(now_ms());
        });
        let job = jobs::spawn(self, &item)?;
        self.0.state.lock().jobs.insert(id.to_string(), job);
        platform_keep_awake(self);
        Ok(())
    }

    /// Pauses a running download and starts it again once it has stopped (it resumes from
    /// what it has), so a changed request takes effect.
    pub(crate) fn restart_job(&self, id: &str) {
        if !self.0.state.lock().restarting.insert(id.to_string()) {
            // Already on its way: the new start reads the item as it is then.
            return;
        }
        self.pause_items(&[id.to_string()]);
        self.when_stopped(id, |core, id| core.start_items(&[id]));
    }

    /// Runs `then` once the item's job has ended. The caller has put the item in
    /// `State::restarting`, which keeps its queue from counting as finished meanwhile.
    fn when_stopped(&self, id: &str, then: impl FnOnce(&Core, String) + Send + 'static) {
        let _rt = crate::rt::enter();
        let core = self.clone();
        let id = id.to_string();
        tokio::spawn(async move {
            let mut stopped = false;
            for _ in 0..600 {
                stopped = !core.0.state.lock().jobs.contains_key(&id);
                // Once more after the job is gone: its outcome is still being written down.
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                if stopped {
                    break;
                }
            }
            if stopped {
                then(&core, id.clone());
            } else {
                tracing::warn!("{id}: didn't stop in time to restart");
            }
            core.0.state.lock().restarting.remove(&id);
        });
    }

    pub fn pause_items(&self, ids: &[String]) {
        for id in ids {
            let job_exists = {
                let st = self.0.state.lock();
                if let Some(job) = st.jobs.get(id) {
                    job.pause();
                    true
                } else {
                    false
                }
            };
            if !job_exists {
                // Queued/idle items simply leave the queue's waiting list.
                {
                    let mut st = self.0.state.lock();
                    let queue = st
                        .items
                        .get(id)
                        .filter(|i| i.status == Status::Queued)
                        .and_then(|i| i.queue_id.clone());
                    if let Some(q) = queue {
                        st.queue_runs.entry(q).or_default().paused = true;
                    }
                }
                self.with_item(id, |i| {
                    if i.status == Status::Queued {
                        i.status = Status::Paused;
                    }
                });
            }
        }
    }

    pub fn pause_all(&self) {
        let ids: Vec<String> = {
            let st = self.0.state.lock();
            st.items
                .values()
                .filter(|i| i.status.is_active() || i.status == Status::Queued)
                .map(|i| i.id.clone())
                .collect()
        };
        self.pause_items(&ids);
    }

    pub fn resume_all(&self) {
        let _rt = crate::rt::enter();
        let ids: Vec<String> = {
            let st = self.0.state.lock();
            st.items
                .values()
                .filter(|i| {
                    !i.trashed && matches!(i.status, Status::Paused | Status::Failed | Status::Idle)
                })
                .map(|i| i.id.clone())
                .collect()
        };
        self.start_items(&ids);
    }

    /// "Remove downloads whose files were deleted" (Settings › General): finished downloads whose
    /// file is gone from a folder that's still there leave the list. A missing folder (an
    /// unplugged drive) keeps them, and so do torrents, whose folder can be named differently.
    /// Returns how many were removed.
    pub async fn remove_deleted_files(&self) -> usize {
        if !self.settings().general.remove_deleted_files {
            return 0;
        }
        let gone = self.missing_files();
        if gone.is_empty() {
            return 0;
        }
        match self.delete_items(&gone, false, true).await {
            Ok(()) => {
                tracing::info!("removed {} downloads whose files were deleted", gone.len());
                gone.len()
            }
            Err(e) => {
                tracing::warn!("could not remove downloads whose files were deleted: {e:#}");
                0
            }
        }
    }

    /// "Remove finished downloads from the list after…" (#224): finished downloads that finished
    /// longer ago leave the list. Their files stay, and so do downloads kept with "Keep in list".
    /// Returns how many left.
    pub async fn remove_old_finished(&self) -> usize {
        let days = self.settings().general.remove_finished_after_days;
        if days == 0 {
            return 0;
        }
        let cutoff = now_ms() - i64::from(days) * 86_400_000;
        let old: Vec<String> = {
            let st = self.0.state.lock();
            st.items
                .values()
                .filter(|i| {
                    i.status == Status::Completed
                        && !i.trashed
                        && !i.pinned
                        && i.finished_at.is_some_and(|f| f < cutoff)
                })
                .map(|i| i.id.clone())
                .collect()
        };
        if old.is_empty() {
            return 0;
        }
        match self.delete_items(&old, false, true).await {
            Ok(()) => {
                tracing::info!(
                    "removed {} finished downloads older than {days} days",
                    old.len()
                );
                old.len()
            }
            Err(e) => {
                tracing::warn!("could not remove old finished downloads: {e:#}");
                0
            }
        }
    }

    /// Finished downloads whose file is no longer where Prism saved it: moved, renamed or
    /// deleted outside Prism (#225). Only where the folder itself is there, so an unplugged drive
    /// or a network share that's away doesn't count as missing. Torrents (folders of files) aren't
    /// checked.
    pub fn missing_files(&self) -> Vec<String> {
        let finished: Vec<(String, PathBuf, PathBuf)> = {
            let st = self.0.state.lock();
            st.items
                .values()
                .filter(|i| {
                    i.status == Status::Completed
                        && !i.trashed
                        && i.kind != ItemKind::Torrent
                        && !i.file_name.is_empty()
                })
                .map(|i| (i.id.clone(), i.save_dir.clone(), i.path()))
                .collect()
        };
        finished
            .into_iter()
            .filter(|(_, dir, path)| dir.is_dir() && !path.exists())
            .map(|(id, _, _)| id)
            .collect()
    }

    /// Delete items. With `use_trash` (and not `permanent`) they move to Trash and can be
    /// restored; otherwise they are forgotten. `delete_files` also removes data on disk.
    pub async fn delete_items(
        &self,
        ids: &[String],
        delete_files: bool,
        permanent: bool,
    ) -> Result<()> {
        let use_trash = self.settings().general.use_trash && !permanent;
        let mut removed = Vec::new();
        for id in ids {
            let Some(item) = self.item(id) else { continue };
            // Its files are closed before anything happens to them.
            self.stop_sharing_item(id).await;
            let leaving_list = !use_trash || item.trashed;
            if leaving_list || delete_files {
                let job = self.0.state.lock().jobs.remove(id);
                if let Some(job) = job {
                    job.cancel(delete_files);
                }
                if item.kind == ItemKind::Torrent
                    && let (Some(t), Some(hash)) = (self.0.torrent.get(), jobs::torrent_hash(&item))
                {
                    let _ = t.remove(&hash, delete_files).await;
                }
            } else if let Some(job) = self.0.state.lock().jobs.get(id) {
                // Into the trash: pause (not cancel) so the resume point is saved and the
                // download continues where it stopped once it is restored.
                job.pause();
            }
            if delete_files {
                remove_item_files(&item);
            } else if leaving_list && item.status != Status::Completed {
                // A partial file can't be resumed once its item is gone: don't leave it behind.
                remove_partial_files(&item);
            }
            if !leaving_list {
                self.with_item(id, |i| {
                    i.trashed = true;
                    if i.status.is_active() || i.status == Status::Queued {
                        i.status = Status::Paused;
                    }
                    if delete_files {
                        i.downloaded = 0;
                        i.resume = None;
                        if i.status == Status::Completed {
                            i.status = Status::Idle;
                        }
                    }
                });
            } else {
                self.0.state.lock().items.remove(id);
                self.0.db.delete_download(id)?;
                removed.push(id.clone());
            }
        }
        if !removed.is_empty() {
            self.emit(CoreEvent::ItemsRemoved(removed));
        }
        Ok(())
    }

    pub fn restore_items(&self, ids: &[String]) {
        for id in ids {
            self.with_item(id, |i| i.trashed = false);
        }
    }

    pub async fn empty_trash(&self) -> Result<()> {
        let ids: Vec<String> = self
            .0
            .state
            .lock()
            .items
            .values()
            .filter(|i| i.trashed)
            .map(|i| i.id.clone())
            .collect();
        self.delete_items(&ids, false, true).await
    }

    /// Remove finished items from the list (files stay on disk).
    pub async fn remove_completed(&self) -> Result<()> {
        let ids: Vec<String> = self
            .0
            .state
            .lock()
            .items
            .values()
            .filter(|i| i.status == Status::Completed && !i.trashed && !i.pinned)
            .map(|i| i.id.clone())
            .collect();
        self.delete_items(&ids, false, false).await
    }

    /// Keep downloads in the list when "Remove completed" clears the others (#217), or stop.
    pub fn set_pinned(&self, ids: &[String], pinned: bool) {
        for id in ids {
            self.with_item(id, |i| i.pinned = pinned);
        }
    }

    /// Settings › Statistics: totals of the downloads finished so far.
    pub fn statistics(&self) -> Result<crate::stats::Statistics> {
        Ok(self.0.db.statistics()?)
    }

    /// Settings › Statistics › Clear.
    pub fn clear_statistics(&self) -> Result<()> {
        Ok(self.0.db.clear_stats()?)
    }

    /// Download again from scratch (keeps settings, discards data).
    pub fn redownload(&self, id: &str) -> Result<()> {
        let _rt = crate::rt::enter();
        if self.shares_item(id) {
            let core = self.clone();
            let id = id.to_string();
            tokio::spawn(async move {
                core.stop_sharing_item(&id).await;
                if let Err(e) = core.redownload(&id) {
                    tracing::warn!("download {id} again: {e:#}");
                }
            });
            return Ok(());
        }
        // A running download first has to end: until then it holds its files, and its report
        // of having been cancelled would be taken for the new run's.
        let running = {
            let mut st = self.0.state.lock();
            let running = st.jobs.get(id).cloned();
            if running.is_some() && !st.restarting.insert(id.to_string()) {
                return Err(anyhow!("The download is still stopping. Try again in a moment."));
            }
            running
        };
        if let Some(job) = running {
            job.cancel(true);
            self.when_stopped(id, |core, id| {
                if core.reset_item(&id).is_ok() {
                    core.start_items(&[id]);
                }
            });
            return Ok(());
        }
        self.reset_item(id)?;
        self.start_item(id)
    }

    /// Discards what an item has downloaded, so its next start begins from zero.
    fn reset_item(&self, id: &str) -> Result<()> {
        let item = self.item(id).ok_or_else(|| anyhow!("unknown item"))?;
        remove_item_files(&item);
        self.with_item(id, |i| {
            i.downloaded = 0;
            i.resume = None;
            i.status = Status::Idle;
            i.error = None;
            i.finished_at = None;
            i.trashed = false;
        });
        Ok(())
    }

    pub fn item_details(&self, id: &str) -> Option<ItemDetails> {
        let st = self.0.state.lock();
        let item = st.items.get(id)?.clone();
        let job = st.jobs.get(id);
        Some(ItemDetails {
            segments: job
                .map(|j| j.segments())
                .unwrap_or_else(|| jobs::stored_segments(&item)),
            progress: job.map(|j| j.progress(&item)),
            speed_history: st
                .speed_history
                .get(id)
                .map(|h| h.iter().copied().collect())
                .unwrap_or_default(),
            torrent: job.and_then(|j| j.torrent_details(self)),
            item,
        })
    }

    // ----- background loops -------------------------------------------------------------------

    fn spawn_background(&self, mut outcomes: mpsc::UnboundedReceiver<JobOutcome>) {
        // Job outcomes.
        let core = self.clone();
        tokio::spawn(async move {
            while let Some(outcome) = outcomes.recv().await {
                core.handle_outcome(outcome).await;
            }
        });
        // Live progress at 4 Hz, speed history at 2 Hz.
        let core = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(250));
            let mut n: u64 = 0;
            loop {
                tick.tick().await;
                n += 1;
                core.progress_tick(n.is_multiple_of(2));
            }
        });
        // Checkpoints every 2 s.
        let core = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(2));
            loop {
                tick.tick().await;
                core.checkpoint().await;
            }
        });
        // Queue admission and schedules every second.
        let core = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            loop {
                tick.tick().await;
                core.queue_tick();
            }
        });
        // Torrents being shared: progress, and the limit that ends it.
        let core = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(2));
            let mut looks = 0u32;
            loop {
                tick.tick().await;
                core.sharing_tick().await;
                looks = (looks + 1) % 30;
                if looks == 0 && core.is_sharing() {
                    core.store_shares();
                }
            }
        });
        self.spawn_auto_limit();
        self.spawn_usage();
        self.spawn_tracker_updates();
    }

    fn progress_tick(&self, sample_history: bool) {
        // Sent while the state is locked: a job that finishes meanwhile (handle_outcome takes the
        // same lock to remove it) announces its end only after this progress, never before it
        // (#41: late progress kept a finished row "downloading").
        let mut st = self.0.state.lock();
        let progress: Vec<Progress> = {
            let mut out = Vec::new();
            let ids: Vec<String> = st.jobs.keys().cloned().collect();
            for id in ids {
                let Some(item) = st.items.get(&id) else {
                    continue;
                };
                let p = st.jobs[&id].progress(item);
                if sample_history {
                    let h = st.speed_history.entry(id.clone()).or_default();
                    h.push_back(p.speed);
                    while h.len() > SPEED_HISTORY {
                        h.pop_front();
                    }
                }
                if let Some(item) = st.items.get_mut(&id) {
                    item.downloaded = p.downloaded;
                    if p.size.is_some() {
                        item.size = p.size;
                    }
                    if item.status != p.status && p.status.is_active() {
                        item.status = p.status;
                    }
                }
                st.dirty.insert(id.clone());
                out.push(p);
            }
            out
        };
        if !progress.is_empty() {
            self.emit(CoreEvent::Progress(progress));
        }
        drop(st);
    }

    /// Persist resume state of running jobs. Each job's checkpoint flushes and fsyncs its
    /// data first, so the stored state never claims bytes that are not on disk.
    pub async fn checkpoint(&self) {
        let jobs: Vec<(String, Job)> = {
            let st = self.0.state.lock();
            st.jobs
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        };
        for (id, job) in jobs {
            if let Some(resume) = job.checkpoint().await {
                let mut st = self.0.state.lock();
                if let Some(item) = st.items.get_mut(&id) {
                    item.resume = Some(resume);
                }
            }
        }
        let dirty: Vec<DownloadItem> = {
            let mut st = self.0.state.lock();
            let ids: Vec<String> = st.dirty.drain().collect();
            ids.iter()
                .filter_map(|id| st.items.get(id).cloned())
                .collect()
        };
        if !dirty.is_empty()
            && let Err(e) = self.0.db.upsert_downloads(&dirty)
        {
            tracing::error!("checkpoint failed: {e}");
        }
    }

    async fn handle_outcome(&self, outcome: JobOutcome) {
        let id = outcome.id.clone();
        {
            let mut st = self.0.state.lock();
            st.jobs.remove(&id);
            if let Some(q) = st.items.get(&id).and_then(|i| i.queue_id.clone()) {
                let run = st.queue_runs.entry(q).or_default();
                match &outcome.result {
                    jobs::JobResult::Completed { .. } => {
                        run.completed = true;
                        run.paused = false;
                    }
                    jobs::JobResult::Failed { .. } => run.paused = false,
                    jobs::JobResult::Paused { .. } => run.paused = true,
                    jobs::JobResult::Cancelled => {}
                }
            }
        }
        platform_keep_awake(self);
        match outcome.result {
            jobs::JobResult::Completed { path, size } => {
                let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                self.with_item(&id, |i| {
                    i.status = Status::Processing;
                    if let Some(name) = file_name {
                        i.file_name = name;
                    }
                    if let Some(dir) = path.parent() {
                        i.save_dir = dir.to_path_buf();
                    }
                    i.size = Some(size);
                    i.downloaded = size;
                    i.resume = None;
                });
                let av = self.settings().antivirus;
                let scan = crate::antivirus::scan(&av, &path).await;
                let error = match &scan {
                    crate::antivirus::ScanResult::Infected { detail } => {
                        Some(format!("Antivirus: threat detected\n{detail}"))
                    }
                    _ => None,
                };
                let item = self.with_item(&id, |i| {
                    i.finished_at = Some(now_ms());
                    if let Some(e) = &error {
                        i.status = Status::Failed;
                        i.error = Some(e.clone());
                    } else {
                        i.status = Status::Completed;
                        i.error = None;
                        // Browser cookies and passwords were only needed to fetch the file.
                        forget_credentials(i);
                        #[cfg(unix)]
                        if i.kind == ItemKind::Video {
                            // Tools can leave the output executable; a video never should be.
                            use std::os::unix::fs::PermissionsExt;
                            let _ = std::fs::set_permissions(
                                &path,
                                std::fs::Permissions::from_mode(0o644),
                            );
                        }
                    }
                    i.clone()
                });
                if let Some(item) = item {
                    let s = self.settings();
                    if item.status == Status::Completed
                        && s.downloads.mark_of_the_web
                        && !matches!(item.kind, ItemKind::Http | ItemKind::Ftp)
                    {
                        // The Mark of the Web, as the engine gives what it fetches itself.
                        let (url, referer) = (item.url.clone(), item.referer.clone());
                        let _ = tokio::task::spawn_blocking(move || {
                            prism_engine::zone::mark_all(&path, &url, referer.as_deref())
                        })
                        .await;
                    }
                    if item.status == Status::Completed {
                        // Settings › Statistics.
                        if let Err(e) = self.0.db.add_stats(&[crate::stats::StatEntry::of(&item)]) {
                            tracing::warn!("statistics: {e}");
                        }
                        if s.sounds.enabled && s.sounds.on_complete {
                            self.emit(CoreEvent::PlaySound {
                                kind: "complete".into(),
                            });
                        }
                        self.emit(CoreEvent::Completed(item));
                    } else {
                        self.emit(CoreEvent::Failed(item));
                    }
                }
            }
            jobs::JobResult::Paused { resume } => {
                self.with_item(&id, |i| {
                    if resume.is_some() {
                        i.resume = resume;
                    }
                    if i.status != Status::Completed {
                        i.status = Status::Paused;
                    }
                });
            }
            jobs::JobResult::Cancelled => {}
            jobs::JobResult::Failed {
                error,
                resume,
                resumable,
            } => {
                let item = self.with_item(&id, |i| {
                    i.status = Status::Failed;
                    i.error = Some(error.clone());
                    if resume.is_some() {
                        i.resume = resume;
                    }
                    if let Some(r) = resumable {
                        i.resumable = Some(r);
                    }
                    i.clone()
                });
                if let Some(item) = item {
                    let s = self.settings();
                    if s.sounds.enabled && s.sounds.on_failed {
                        self.emit(CoreEvent::PlaySound {
                            kind: "failed".into(),
                        });
                    }
                    self.emit(CoreEvent::Failed(item));
                }
            }
        }
        // Persist immediately: completion/failure must survive a crash right after.
        let item = self.item(&id);
        if let Some(item) = item {
            let _ = self.0.db.upsert_download(&item);
        }
    }

    // ----- torrent & clipboard ------------------------------------------------------------------

    /// Torrents turned off: pause the torrent downloads and shut the session down, which ends
    /// every BitTorrent connection now (DHT, peers, trackers, UPnP).
    fn stop_torrents(&self) {
        let running: Vec<String> = {
            let st = self.0.state.lock();
            st.items
                .values()
                .filter(|i| i.kind == ItemKind::Torrent && st.jobs.contains_key(&i.id))
                .map(|i| i.id.clone())
                .collect()
        };
        self.pause_items(&running);
        self.forget_shares();
        if self.0.torrent.get().is_none() {
            tracing::info!("connection: torrents turned off; the torrent session wasn't running");
            return;
        }
        self.0
            .torrent_stopped
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let _rt = crate::rt::enter();
        let core = self.clone();
        tokio::spawn(async move {
            if let Some(t) = core.0.torrent.get() {
                t.shutdown().await;
            }
            tracing::info!("connection: torrents turned off; the torrent session is shut down");
        });
    }

    pub(crate) async fn torrent_engine(&self) -> Result<&prism_torrent::TorrentEngine> {
        let data_dir = self.0.data_dir.clone();
        let settings = self.settings();
        if !settings.connection.torrents_enabled {
            return Err(anyhow!(
                "Torrents are turned off (Settings › Torrents)."
            ));
        }
        if self
            .0
            .torrent_stopped
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return Err(anyhow!(
                "Torrents were turned off. Restart Prism Relay to use them again."
            ));
        }
        let default_dir = settings.downloads.default_dir.clone();
        let keep = self.torrents_to_keep();
        let route_taken = &self.0.torrent_route;
        let tunnel_kept = &self.0.torrent_tunnel;
        let engine = self
            .0
            .torrent
            .get_or_try_init(|| async move {
                // Beta: peers through the Cloudflare Worker, via a local SOCKS5 tunnel that
                // lives as long as the session (the app).
                let tunnel = match jobs::torrent_relay(&settings) {
                    Some(relay) => match prism_engine::start_tcp_tunnel(&relay).await {
                        Ok(tunnel) => {
                            tracing::info!("torrents go through the Cloudflare Worker relay");
                            let proxy = format!("socks5://{}", tunnel.addr());
                            *tunnel_kept.lock() = Some(tunnel);
                            Some(proxy)
                        }
                        Err(e) => {
                            tracing::warn!("torrent relay tunnel didn't start: {e}");
                            None
                        }
                    },
                    None => None,
                };
                let relayed = tunnel.is_some();
                let proxy = tunnel.or_else(|| jobs::torrent_proxy_url(&settings));
                let (taken, route) = if relayed {
                    ("relay", "peers through the Cloudflare Worker relay")
                } else if settings.v2ray.carries_torrents() {
                    ("v2ray", "peers through V2Ray")
                } else if proxy.is_some() {
                    ("proxy", "peers through the SOCKS5 proxy")
                } else {
                    ("direct", "peers connected directly")
                };
                let engine = prism_torrent::TorrentEngine::start(
                    &data_dir.join("torrent-session"),
                    default_dir,
                    &|hash| keep(hash),
                    proxy,
                )
                .await?;
                let _ = route_taken.set(taken);
                tracing::info!(
                    "connection: torrent session started: {}; DHT, trackers, local peer discovery and UPnP port mapping on; {route}",
                    engine
                        .listen_addr()
                        .map(|a| format!("listening on port {}", a.port()))
                        .unwrap_or_else(|| "not listening".into()),
                );
                anyhow::Ok(engine)
            })
            .await?;
        self.push_speed_limit();
        // The region may have changed while the session started.
        self.switch_torrent_relay(&self.settings());
        engine.set_extra_trackers(self.trackers_to_add(&self.settings().connection));
        Ok(engine)
    }

    /// Which saved torrents the session should load again: the ones of downloads that aren't
    /// finished. A finished torrent loaded again holds its files open and brings deleted ones
    /// back (#82). Torrents no download knows are dropped too, unless an unfinished torrent's
    /// hash isn't known yet (it might be that one).
    fn torrents_to_keep(&self) -> impl Fn(&str) -> bool + Send + Sync + 'static {
        let mut active = std::collections::HashSet::new();
        let mut finished = std::collections::HashSet::new();
        let mut unknown = false;
        for i in self.0.state.lock().items.values() {
            if i.kind != ItemKind::Torrent {
                continue;
            }
            match (jobs::torrent_hash(i), i.status == Status::Completed) {
                (Some(h), false) => {
                    active.insert(h.to_ascii_lowercase());
                }
                (Some(h), true) => {
                    finished.insert(h.to_ascii_lowercase());
                }
                (None, false) => unknown = true,
                (None, true) => {}
            }
        }
        // Shared until its limit is reached: it goes on (`load_shares` looked at its files).
        let shared: std::collections::HashSet<String> =
            self.0.sharing.lock().keys().cloned().collect();
        move |hash: &str| {
            shared.contains(hash)
                || active.contains(hash)
                || (unknown && !finished.contains(hash))
        }
    }

    fn start_clipboard_monitor(&self) {
        let weak = Arc::downgrade(&self.0);
        let weak2 = weak.clone();
        let monitor = crate::clipboard::ClipboardMonitor::spawn(
            move || {
                let inner = weak.upgrade()?;
                let st = inner.state.lock();
                st.settings
                    .clipboard
                    .monitor
                    .then(|| st.settings.capture.extensions.clone())
            },
            move |urls| {
                if let Some(inner) = weak2.upgrade() {
                    let _ = inner.events.send(CoreEvent::ClipboardUrls(urls));
                }
            },
        );
        *self.0.clipboard.lock() = Some(monitor);
    }

    /// Flush everything before exit.
    /// Shut down for an app restart (in-app update): remember what was downloading or waiting
    /// in a queue, so [`Core::start`] continues it in the new version.
    pub async fn shutdown_for_restart(&self) {
        let running: Vec<(String, bool)> = {
            let st = self.0.state.lock();
            st.items
                .values()
                .filter(|i| !i.trashed && (i.status.is_active() || i.status == Status::Queued))
                .map(|i| (i.id.clone(), i.status == Status::Queued))
                .collect()
        };
        if let Ok(json) = serde_json::to_vec(&running) {
            let _ = std::fs::write(self.0.data_dir.join(RESUME_FILE), json);
        }
        self.shutdown().await;
    }

    fn resume_after_restart(&self) {
        let path = self.0.data_dir.join(RESUME_FILE);
        let Ok(data) = std::fs::read(&path) else {
            return;
        };
        let _ = std::fs::remove_file(&path);
        let Ok(list) = serde_json::from_slice::<Vec<(String, bool)>>(&data) else {
            return;
        };
        self.continue_items(list);
    }

    /// Starts again downloads that were running (`false`) or waiting in a queue (`true`).
    fn continue_items(&self, list: Vec<(String, bool)>) {
        let mut start = Vec::new();
        for (id, queued) in list {
            let Some(item) = self.item(&id) else { continue };
            if item.trashed || item.status == Status::Completed {
                continue;
            }
            if queued {
                // Waiting items go back to their queue, which admits them as before.
                self.with_item(&id, |i| i.status = Status::Queued);
            } else {
                start.push(id);
            }
        }
        if !start.is_empty() {
            tracing::info!("continuing {} download(s) after restart", start.len());
            self.start_items(&start);
        }
    }

    pub async fn shutdown(&self) {
        let ids: Vec<String> = self.0.state.lock().jobs.keys().cloned().collect();
        self.checkpoint().await;
        self.pause_items(&ids);
        // Give jobs a moment to flush and report.
        for _ in 0..20 {
            if self.0.state.lock().jobs.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        self.checkpoint().await;
        // Before the session pauses them: the next look would start them again.
        self.store_shares();
        self.0.sharing.lock().clear();
        if let Some(t) = self.0.torrent.get() {
            t.shutdown().await;
        }
        self.stop_v2ray().await;
        self.0.ipc.lock().take();
        self.store_usage();
        self.store_traffic();
        platform::set_keep_awake(false);
        // Fold the write-ahead log back into prism.db so the file on disk is complete.
        self.0.db.checkpoint();
    }

    // ----- import / export -----------------------------------------------------------------------

    /// Export the download list (without resume data) as JSON.
    pub fn export_list(&self) -> Result<String> {
        let st = self.0.state.lock();
        let mut items: Vec<&DownloadItem> = st.items.values().filter(|i| !i.trashed).collect();
        items.sort_by_key(|i| i.added_at);
        let list: Vec<serde_json::Value> = items
            .iter()
            .map(|i| {
                serde_json::json!({
                    "url": i.url, "fileName": i.file_name, "saveDir": i.save_dir, "category": i.category,
                    "description": i.description, "referer": i.referer, "status": i.status, "size": i.size,
                    "checksum": i.checksum, "kind": i.kind,
                })
            })
            .collect();
        Ok(serde_json::to_string_pretty(
            &serde_json::json!({"app": "prism", "version": 1, "items": list}),
        )?)
    }

    /// Import a list exported by [`export_list`] or a plain text file with one URL per line.
    pub fn import_list(&self, text: &str) -> Result<usize> {
        let urls: Vec<ImportedEntry> =
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
                v["items"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|i| {
                                Some((
                                    i["url"].as_str()?.to_string(),
                                    i["fileName"].as_str().map(String::from),
                                    i["saveDir"].as_str().map(PathBuf::from),
                                    i["description"].as_str().map(String::from),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                text.lines()
                    .map(str::trim)
                    .filter(|l| l.contains("://") || l.starts_with("magnet:"))
                    .map(|l| (l.to_string(), None, None, None))
                    .collect()
            };
        let count = urls.len();
        let entries = urls
            .into_iter()
            .map(|(url, name, dir, desc)| capture::NewItem {
                url,
                file_name: name,
                save_dir: dir,
                description: desc.unwrap_or_default(),
                ..Default::default()
            })
            .collect();
        self.add_items(entries, StartMode::Later)?;
        Ok(count)
    }

    pub fn export_settings(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(&self.settings())?)
    }

    /// Settings from an exported file. A file can come from anyone, so it doesn't choose which
    /// programs Prism runs (GHSA-p4jr-mgjh-7vfr): the custom virus scanner's command and its
    /// arguments, and the yt-dlp and ffmpeg paths stay this computer's. A file that asks for the
    /// custom scanner keeps the scanner set here; the built-in ones (Auto, Defender, ClamAV) and
    /// everything else come from the file.
    pub fn import_settings(&self, text: &str) -> Result<Settings> {
        let mut s: Settings = serde_json::from_str(text).context("not a Prism Relay settings file")?;
        let current = self.settings();
        s.antivirus.command = current.antivirus.command;
        s.antivirus.args = current.antivirus.args;
        if s.antivirus.kind == crate::settings::AntivirusKind::Custom {
            s.antivirus.kind = current.antivirus.kind;
        }
        s.video.ytdlp_path = current.video.ytdlp_path;
        s.video.ffmpeg_path = current.video.ffmpeg_path;
        // Nor whether agents and scripts may control Prism (#232).
        s.automation = current.automation;
        // Nor whether V2Ray, another program, runs, or what the whole computer goes through.
        s.v2ray.enabled = current.v2ray.enabled;
        s.v2ray.tunnel = current.v2ray.tunnel;
        s.v2ray.kill_switch = current.v2ray.kill_switch;
        s.proxy.tunnel = current.proxy.tunnel;
        s.proxy.kill_switch = current.proxy.kill_switch;
        self.replace_settings(s)
    }

    /// Zip logs, settings (without proxy password) and a redacted item summary.
    pub fn export_diagnostics(&self, target: &Path) -> Result<()> {
        use std::io::Write;
        let file = std::fs::File::create(target)?;
        let mut zip = zip::ZipWriter::new(file);
        let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut settings = self.settings();
        settings.proxy.password = String::new();
        if !settings.proxy.relay_key.is_empty() {
            settings.proxy.relay_key = "(set)".into();
        }
        for server in &mut settings.v2ray.servers {
            server.link = "(set)".into();
        }
        if !settings.hugging_face.token.is_empty() {
            settings.hugging_face.token = "(set)".into();
        }
        zip.start_file("settings.json", opts)?;
        zip.write_all(serde_json::to_string_pretty(&settings)?.as_bytes())?;
        let summary: Vec<serde_json::Value> = {
            let st = self.0.state.lock();
            st.items
                .values()
                .map(|i| {
                    let host = url::Url::parse(&i.url).ok().and_then(|u| u.host_str().map(String::from));
                    serde_json::json!({"id": i.id, "kind": i.kind, "host": host, "status": i.status,
                        "error": i.error, "size": i.size, "downloaded": i.downloaded, "resumable": i.resumable})
                })
                .collect()
        };
        zip.start_file("items.json", opts)?;
        zip.write_all(serde_json::to_string_pretty(&summary)?.as_bytes())?;
        let info = serde_json::json!({
            "version": crate::APP_VERSION, "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
            "ipcPort": self.ipc_port(),
        });
        zip.start_file("system.json", opts)?;
        zip.write_all(serde_json::to_string_pretty(&info)?.as_bytes())?;
        if let Ok(dir) = std::fs::read_dir(self.0.data_dir.join("logs")) {
            for entry in dir.flatten() {
                let path = entry.path();
                if path.is_file()
                    && let Ok(bytes) = std::fs::read(&path)
                {
                    zip.start_file(
                        format!("logs/{}", entry.file_name().to_string_lossy()),
                        opts,
                    )?;
                    zip.write_all(&bytes)?;
                }
            }
        }
        zip.finish()?;
        Ok(())
    }
}

/// `(url, file name, folder, description)` of an imported list entry.
type ImportedEntry = (String, Option<String>, Option<PathBuf>, Option<String>);

fn platform_keep_awake(core: &Core) {
    let busy = !core.0.state.lock().jobs.is_empty();
    platform::set_keep_awake(busy);
}

use crate::platform;

/// Make a user-typed file name safe for every supported file system.
pub fn sanitize_name(name: &str) -> String {
    prism_engine::filename::sanitize(name)
}

fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        // Different volume: copy + delete.
        Err(_) => {
            std::fs::copy(from, to)?;
            std::fs::remove_file(from)
        }
    }
}

fn remove_item_files(item: &DownloadItem) {
    if file_name_stays_inside(item) {
        let _ = std::fs::remove_file(item.path());
    }
    remove_partial_files(item);
}

/// Whether the item's file name, joined to its folder, stays in that folder. A name can come
/// from outside (a torrent's, an imported list's): `..`, a root or a drive in it would make a
/// delete with files remove something else (GHSA-p4jr-mgjh-7vfr).
fn file_name_stays_inside(item: &DownloadItem) -> bool {
    use std::path::Component;
    !item.file_name.is_empty()
        && Path::new(&item.file_name)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

/// What was running before a restart for an update (see [`Core::shutdown_for_restart`]).
const RESUME_FILE: &str = "resume-after-restart.json";

/// Data folder 0700 and database files 0600 (they hold download history and settings).
fn restrict_permissions(data_dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(data_dir, std::fs::Permissions::from_mode(0o700));
        for f in ["prism.db", "prism.db-wal", "prism.db-shm", "settings.json"] {
            let p = data_dir.join(f);
            if p.exists() {
                let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = data_dir;
}

/// Drops session cookies, passwords and auth headers from a finished item's saved request.
fn forget_credentials(item: &mut DownloadItem) {
    let Some(req) = item.request.as_mut().and_then(|r| r.as_object_mut()) else {
        return;
    };
    for key in ["cookies", "auth"] {
        req.remove(key);
    }
    if let Some(headers) = req.get_mut("headers").and_then(|h| h.as_array_mut()) {
        headers.retain(|h| {
            let name = h.get(0).and_then(|n| n.as_str()).unwrap_or_default();
            !name.eq_ignore_ascii_case("cookie") && !name.eq_ignore_ascii_case("authorization")
        });
    }
}

/// Where the engine keeps the in-progress file (may differ from the item's current name).
fn resume_part_path(item: &DownloadItem) -> Option<PathBuf> {
    let r = item.resume.as_ref()?;
    r.get("part_path")
        .or_else(|| r.get("partPath"))
        .and_then(|v| v.as_str())
        .map(PathBuf::from)
}

/// The in-progress file, its sidecar directory and a video's temp folder.
fn remove_partial_files(item: &DownloadItem) {
    if let Some(part) = resume_part_path(item) {
        // Only Prism's own partial files/folders (the path may come from an imported list).
        let name = part
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.ends_with(".prismpart.d") && part.is_dir() {
            let _ = std::fs::remove_dir_all(&part);
        } else if name.ends_with(".prismpart") {
            let _ = std::fs::remove_file(&part);
        }
    }
    if file_name_stays_inside(item) {
        let mut part = item.path().into_os_string();
        part.push(".prismpart");
        let part = PathBuf::from(part);
        let _ = std::fs::remove_file(&part);
        let mut side = part.into_os_string();
        side.push(".d");
        let _ = std::fs::remove_dir_all(PathBuf::from(side));
    }
    if item.kind == ItemKind::Video {
        let _ = std::fs::remove_dir_all(jobs::video_temp_dir(item));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #224: finished downloads leave the list after the chosen days; newer ones, unfinished ones
    /// and kept ones ("Keep in list") stay.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn old_finished_downloads_leave_the_list_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::start(CoreOptions {
            data_dir: dir.path().join("data"),
            ipc: false,
            clipboard: false,
        })
        .await
        .unwrap();
        let ids: Vec<String> = core
            .add_items(
                (0..4)
                    .map(|i| NewItem {
                        url: format!("https://example.invalid/f{i}.zip"),
                        save_dir: Some(dir.path().join("dl")),
                        ..Default::default()
                    })
                    .collect(),
                StartMode::Later,
            )
            .unwrap()
            .into_iter()
            .map(|i| i.id)
            .collect();
        let day = 86_400_000;
        let set = |id: &str, finished: Option<i64>, pinned: bool| {
            core.with_item(id, |i| {
                i.status = if finished.is_some() {
                    Status::Completed
                } else {
                    Status::Paused
                };
                i.finished_at = finished;
                i.pinned = pinned;
            });
        };
        set(&ids[0], Some(now_ms() - 10 * day), false); // old: goes
        set(&ids[1], Some(now_ms() - day / 2), false); // today: stays
        set(&ids[2], Some(now_ms() - 10 * day), true); // kept: stays
        set(&ids[3], None, false); // unfinished: stays
        assert_eq!(core.remove_old_finished().await, 0, "off by default");
        core.update_settings(&serde_json::json!({"general": {"removeFinishedAfterDays": 7}}))
            .unwrap();
        assert_eq!(core.remove_old_finished().await, 1);
        assert!(core.item(&ids[0]).is_none());
        assert!(ids[1..].iter().all(|id| core.item(id).is_some()));
        core.shutdown().await;
    }

    /// GHSA-p4jr-mgjh-7vfr: deleting a download with its files removes only what is in its
    /// folder, whatever its name says.
    #[test]
    fn deleting_with_files_stays_in_the_items_folder() {
        let dir = tempfile::tempdir().unwrap();
        let save_dir = dir.path().join("dl");
        std::fs::create_dir_all(&save_dir).unwrap();
        let outside = dir.path().join("precious.txt");
        std::fs::write(&outside, "keep").unwrap();
        let item = |name: &str| DownloadItem {
            file_name: name.into(),
            save_dir: save_dir.clone(),
            ..Default::default()
        };
        let mut hostile = vec!["../precious.txt".to_string()];
        hostile.push(outside.to_string_lossy().into_owned());
        for name in &hostile {
            assert!(!file_name_stays_inside(&item(name)), "{name}");
            remove_item_files(&item(name));
            assert!(outside.exists(), "{name} removed a file outside the folder");
        }
        // The item's own file still goes.
        let own = save_dir.join("file.zip");
        std::fs::write(&own, "x").unwrap();
        assert!(file_name_stays_inside(&item("file.zip")));
        remove_item_files(&item("file.zip"));
        assert!(!own.exists());
        // So does its partial file.
        let part = save_dir.join("next.zip.prismpart");
        std::fs::write(&part, "x").unwrap();
        remove_item_files(&item("next.zip"));
        assert!(!part.exists());
    }
}

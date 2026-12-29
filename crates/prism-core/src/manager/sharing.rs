//! Sharing (seeding) complete torrents: finished downloads up to the limit set in Settings ›
//! Torrents, and torrents created here ("Create torrent") until the user stops them.
//!
//! A shared torrent is kept in the torrent session and in the `shares` table, so it goes on after
//! a restart, as long as its files are still there: the session would create missing ones again
//! (#82, see `Core::torrents_to_keep`).

use super::Core;
use crate::events::{CoreEvent, SharedTorrent};
use crate::model::{ItemKind, Status, now_ms};
use crate::settings::Connection;
use anyhow::{Context, Result, anyhow, ensure};
use prism_torrent::{TorrentSource, TorrentState, create};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// The largest `.torrent` file written: "Add torrent" doesn't read larger ones.
const MAX_TORRENT_FILE: usize = 16 << 20;

/// What is kept of a shared torrent between two starts.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct StoredShare {
    pub name: String,
    /// The download it came from; `None` for a torrent created here, which has no limit.
    pub item_id: Option<String>,
    pub path: PathBuf,
    /// Bytes on the disk when it began.
    pub size: u64,
    pub uploaded: u64,
    /// How long it has been shared.
    pub secs: f64,
}

/// A torrent kept in the session to share it.
#[derive(Debug, Clone)]
pub(crate) struct Share {
    pub stored: StoredShare,
    /// What the session counted at the last look. It starts again from 0 at every start.
    counted: u64,
    looked: Instant,
}

impl Share {
    fn new(stored: StoredShare) -> Self {
        Self {
            stored,
            counted: 0,
            looked: Instant::now(),
        }
    }

    /// Takes over the session's count of uploaded bytes, and returns what is new.
    fn count(&mut self, session: u64) -> u64 {
        let new = if session >= self.counted {
            session - self.counted
        } else {
            session
        };
        self.counted = session;
        self.stored.uploaded += new;
        // A longer gap is time the computer slept.
        let gap = std::mem::replace(&mut self.looked, Instant::now()).elapsed();
        self.stored.secs += gap.as_secs_f64().min(30.0);
        new
    }
}

/// Bytes of a file, or of all files in a folder, or 0 when it isn't there.
fn size_on_disk(path: &Path) -> u64 {
    create::scan(path).map_or(0, |c| c.size)
}

/// Where the total of uploaded bytes is kept between two starts.
const SEEDED: &str = "seededBytes";

/// What a torrent made of a file or folder would hold.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentContent {
    #[serde(flatten)]
    content: create::Content,
    file_count: usize,
    /// Where the `.torrent` file goes unless another place is picked: next to the content.
    save_to: PathBuf,
}

/// "Create torrent".
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTorrent {
    /// The file or folder.
    pub path: PathBuf,
    /// The `.torrent` file to write.
    pub save_to: PathBuf,
    #[serde(default)]
    pub trackers: Vec<String>,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub private: bool,
    /// Share it from this computer right away.
    #[serde(default)]
    pub share: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedTorrent {
    pub path: PathBuf,
    pub name: String,
    pub info_hash: String,
    /// `None` for a private torrent: a magnet link would look for it outside its trackers.
    pub magnet: Option<String>,
    pub sharing: bool,
    /// Why it isn't shared though it was asked for; the `.torrent` file is there.
    pub share_error: Option<String>,
}

/// Whether a finished download has been shared enough.
fn shared_enough(c: &Connection, uploaded: u64, size: u64, shared_for: Duration) -> bool {
    let minutes = u64::from(c.torrent_seed_minutes);
    let ratio = c.torrent_seed_ratio;
    !c.seeding()
        || (ratio > 0.0 && uploaded as f64 >= size as f64 * ratio)
        || (minutes > 0 && shared_for >= Duration::from_secs(minutes * 60))
}

fn torrent_file_name(path: &Path) -> Option<PathBuf> {
    let mut name = path.file_name()?.to_os_string();
    name.push(".torrent");
    Some(path.with_file_name(name))
}

fn magnet(info_hash: &str, name: &str, trackers: &[String]) -> String {
    let encode = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
    // `+` for a space is read literally by some clients.
    let encode = |s: &str| encode(s).replace('+', "%20");
    let mut out = format!("magnet:?xt=urn:btih:{info_hash}&dn={}", encode(name));
    for t in trackers {
        out.push_str("&tr=");
        out.push_str(&encode(t));
    }
    out
}

impl Core {
    /// The torrents shared now, by name.
    pub fn shared_torrents(&self) -> Vec<SharedTorrent> {
        let shares = self.0.sharing.lock().clone();
        let Some(engine) = self.0.torrent.get() else {
            return Vec::new();
        };
        let mut list: Vec<SharedTorrent> = shares
            .into_iter()
            .filter_map(|(info_hash, s)| {
                let p = engine.progress(&info_hash)?;
                Some(SharedTorrent {
                    info_hash,
                    name: s.stored.name,
                    item_id: s.stored.item_id,
                    size: p.total,
                    uploaded: s.stored.uploaded,
                    upload_speed: p.upload_speed,
                    peers: p.peers,
                    secs: s.stored.secs as u64,
                })
            })
            .collect();
        list.sort_by(|a, b| {
            (a.name.to_lowercase(), &a.info_hash).cmp(&(b.name.to_lowercase(), &b.info_hash))
        });
        list
    }

    pub(crate) fn is_sharing(&self) -> bool {
        !self.0.sharing.lock().is_empty()
    }

    /// Whether this download's torrent is being shared (its files are open).
    pub(crate) fn shares_item(&self, id: &str) -> bool {
        self.0
            .sharing
            .lock()
            .values()
            .any(|s| s.stored.item_id.as_deref() == Some(id))
    }

    /// A download is complete and its torrent stays in the session.
    pub(crate) fn start_sharing(&self, info_hash: &str, item_id: &str, path: &Path) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        tracing::info!("connection: sharing a finished torrent (id {item_id})");
        self.add_share(info_hash, name, Some(item_id.to_string()), path);
    }

    fn add_share(&self, info_hash: &str, name: String, item_id: Option<String>, path: &Path) {
        self.0.sharing.lock().insert(
            info_hash.to_string(),
            Share::new(StoredShare {
                name,
                item_id,
                path: path.to_path_buf(),
                ..Default::default()
            }),
        );
        self.emit(CoreEvent::Sharing(self.shared_torrents()));
        // Kept for the next start once the size of its files is known.
        let (core, hash, path) = (self.clone(), info_hash.to_string(), path.to_path_buf());
        tokio::task::spawn_blocking(move || {
            let size = size_on_disk(&path);
            if let Some(share) = core.0.sharing.lock().get_mut(&hash) {
                share.stored.size = size;
                core.keep_share(&hash, &share.stored);
            }
        });
    }

    fn keep_share(&self, info_hash: &str, share: &StoredShare) {
        // Without files to compare with, it couldn't go on safely.
        if share.size > 0
            && let Err(e) = self.0.db.put_share(info_hash, share)
        {
            tracing::warn!("shared torrents: {e}");
        }
    }

    /// Before the torrent session starts: the torrents to go on sharing. Returns how many. While
    /// torrents are off they are only kept.
    pub(crate) fn load_shares(&self) -> usize {
        let total = self.0.db.get_setting(SEEDED).ok().flatten();
        let total = total.and_then(|v| v.parse().ok()).unwrap_or(0);
        self.0.seeded.store(total, Ordering::Relaxed);
        if !self.settings().connection.torrents_enabled {
            return 0;
        }
        for (hash, share) in self.0.db.shares().unwrap_or_default() {
            let known = share.item_id.as_deref().is_none_or(|id| {
                self.item(id)
                    .is_some_and(|i| !i.trashed && i.status == Status::Completed)
            });
            if known && size_on_disk(&share.path) >= share.size {
                self.0.sharing.lock().insert(hash, Share::new(share));
            } else {
                tracing::info!(
                    "a shared torrent isn't shared any more: its files or its download are gone"
                );
                let _ = self.0.db.drop_share(&hash);
            }
        }
        self.0.sharing.lock().len()
    }

    pub(crate) fn store_shares(&self) {
        for (hash, share) in self.0.sharing.lock().iter() {
            self.keep_share(hash, &share.stored);
        }
        let total = self.seeded_bytes().to_string();
        if let Err(e) = self.0.db.set_setting(SEEDED, &total) {
            tracing::warn!("shared torrents: {e}");
        }
    }

    /// Everything uploaded to other people so far, over all torrents and starts.
    pub fn seeded_bytes(&self) -> u64 {
        self.0.seeded.load(Ordering::Relaxed)
    }

    /// Uploaded by a torrent that is over and isn't shared.
    pub(crate) fn count_uploaded(&self, bytes: u64) {
        self.0.seeded.fetch_add(bytes, Ordering::Relaxed);
        self.store_shares();
    }

    /// Ends sharing a torrent: it leaves the session, its files stay.
    pub async fn stop_sharing(&self, info_hash: &str) {
        // Whoever takes it out of the list also takes it out of the session.
        if self.0.sharing.lock().remove(info_hash).is_none() {
            return;
        }
        let _ = self.0.db.drop_share(info_hash);
        self.store_shares();
        if let Some(engine) = self.0.torrent.get()
            && let Err(e) = engine.remove(info_hash, false).await
        {
            tracing::warn!("stop sharing: {e:#}");
        }
        self.emit(CoreEvent::Sharing(self.shared_torrents()));
    }

    pub(crate) async fn stop_sharing_item(&self, id: &str) {
        let hash = self
            .0
            .sharing
            .lock()
            .iter()
            .find(|(_, s)| s.stored.item_id.as_deref() == Some(id))
            .map(|(h, _)| h.clone());
        if let Some(hash) = hash {
            self.stop_sharing(&hash).await;
        }
    }

    /// Torrents were turned off; the session closes the torrents itself. They go on once torrents
    /// are on again and the app has restarted.
    pub(crate) fn forget_shares(&self) {
        self.store_shares();
        let had = !std::mem::take(&mut *self.0.sharing.lock()).is_empty();
        if had {
            self.emit(CoreEvent::Sharing(Vec::new()));
        }
    }

    /// Ends what has been shared enough, and reports the rest.
    pub(crate) async fn sharing_tick(&self) {
        let Some(engine) = self.0.torrent.get().filter(|_| self.is_sharing()) else {
            return;
        };
        let shares = {
            let mut shares = self.0.sharing.lock();
            for (hash, share) in shares.iter_mut() {
                if let Some(p) = engine.progress(hash) {
                    let new = share.count(p.uploaded);
                    self.0.seeded.fetch_add(new, Ordering::Relaxed);
                }
            }
            shares.clone()
        };
        let c = self.settings().connection;
        for (hash, share) in shares {
            let over = match engine.progress(&hash) {
                None => Some("it left the session"),
                Some(p) if p.state == TorrentState::Error => Some("its files can't be read"),
                // The session loads every torrent paused.
                Some(p) if p.state == TorrentState::Paused && p.finished => {
                    match engine.resume(&hash).await {
                        Ok(()) => {
                            tracing::info!("connection: sharing a torrent again after a restart");
                            None
                        }
                        Err(_) => Some("it could not be started"),
                    }
                }
                // It would download over the files.
                Some(p) if p.state != TorrentState::Initializing && !p.finished => {
                    Some("its files have changed")
                }
                Some(p) => match &share.stored.item_id {
                    None => None,
                    Some(id) => {
                        let gone = self.item(id).is_none_or(|i| {
                            i.trashed || i.kind != ItemKind::Torrent || i.status == Status::Failed
                        });
                        if gone {
                            Some("its download is gone or failed")
                        } else if shared_enough(
                            &c,
                            share.stored.uploaded,
                            p.total,
                            Duration::from_secs_f64(share.stored.secs),
                        ) {
                            Some("the limit is reached")
                        } else {
                            None
                        }
                    }
                },
            };
            if let Some(why) = over {
                tracing::info!("connection: stopped sharing a torrent: {why}");
                self.stop_sharing(&hash).await;
            }
        }
        if self.is_sharing() {
            self.emit(CoreEvent::Sharing(self.shared_torrents()));
        }
    }

    // ----- creating -----------------------------------------------------------------------------

    /// Looks at a file or folder for "Create torrent".
    pub async fn torrent_content(&self, path: PathBuf) -> Result<TorrentContent> {
        let content = tokio::task::spawn_blocking(move || create::scan(&path)).await??;
        Ok(TorrentContent {
            save_to: torrent_file_name(&content.path).context("no file name")?,
            file_count: content.files.len(),
            content,
        })
    }

    /// Reads the content and writes its `.torrent` file, reporting `TorrentCreation` events.
    pub async fn create_torrent(&self, args: CreateTorrent) -> Result<CreatedTorrent> {
        ensure!(
            self.settings().connection.torrent_create,
            "creating torrents is turned off (Settings › Torrents)"
        );
        ensure!(
            args.save_to
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("torrent")),
            "the file's name must end in .torrent"
        );
        ensure!(
            args.save_to != args.path,
            "the .torrent file would replace the file it is for"
        );
        let stop = CancellationToken::new();
        {
            let mut creating = self.0.creating_torrent.lock();
            ensure!(creating.is_none(), "another torrent is being created");
            *creating = Some(stop.clone());
        }
        let made = self.write_torrent(&args, stop).await;
        *self.0.creating_torrent.lock() = None;
        let (content, bytes, info_hash, trackers) = made?;
        let mut done = CreatedTorrent {
            path: args.save_to,
            name: content.name.clone(),
            magnet: (!args.private).then(|| magnet(&info_hash, &content.name, &trackers)),
            info_hash,
            sharing: false,
            share_error: None,
        };
        if args.share {
            match self.share_created(&bytes, &content).await {
                Ok(()) => done.sharing = true,
                Err(e) => done.share_error = Some(format!("{e:#}")),
            }
        }
        Ok(done)
    }

    async fn write_torrent(
        &self,
        args: &CreateTorrent,
        stop: CancellationToken,
    ) -> Result<(create::Content, Vec<u8>, String, Vec<String>)> {
        // Checked like the user's extra trackers in Settings.
        let trackers = Connection {
            torrent_trackers: args.trackers.clone(),
            ..Default::default()
        }
        .extra_trackers();
        ensure!(
            !args.private || !trackers.is_empty(),
            "a private torrent needs a tracker: nobody could find it"
        );
        let options = create::Options {
            trackers: trackers.clone(),
            comment: args.comment.trim().to_string(),
            private: args.private,
            created_at: Some(now_ms() / 1000),
        };
        let (path, save_to) = (args.path.clone(), args.save_to.clone());
        let core = self.clone();
        let (content, made) = tokio::task::spawn_blocking(move || -> Result<_> {
            let content = create::scan(&path)?;
            if content.folder {
                // A `.torrent` file that is itself part of the folder's content.
                let replaces = content
                    .files
                    .iter()
                    .any(|(parts, _)| parts.iter().fold(path.clone(), |p, s| p.join(s)) == save_to);
                ensure!(
                    !replaces,
                    "the .torrent file would replace one of the folder's files"
                );
            }
            let total = content.size;
            let mut told = Instant::now();
            let made = create::create(&content, &options, &mut |done| {
                if told.elapsed() >= Duration::from_millis(200) || done == total {
                    told = Instant::now();
                    core.emit(CoreEvent::TorrentCreation { done, total });
                }
                !stop.is_cancelled()
            })?;
            ensure!(
                made.bytes.len() <= MAX_TORRENT_FILE,
                "too many files for one torrent"
            );
            std::fs::write(&save_to, &made.bytes)
                .with_context(|| format!("write {}", save_to.display()))?;
            Ok((content, made))
        })
        .await??;
        Ok((content, made.bytes, made.info_hash, trackers))
    }

    async fn share_created(&self, bytes: &[u8], content: &create::Content) -> Result<()> {
        let engine = self.torrent_engine().await?;
        let source = TorrentSource::File(bytes.to_vec());
        let hash = engine.inspect(&source).await?.info_hash;
        if self.0.sharing.lock().contains_key(&hash) {
            return Ok(());
        }
        engine
            .share(&source, content)
            .await
            .map_err(|e| anyhow!("it could not be shared: {e:#}"))?;
        tracing::info!("connection: sharing a torrent created here");
        self.add_share(&hash, content.name.clone(), None, &content.path);
        Ok(())
    }

    pub fn cancel_create_torrent(&self) {
        if let Some(stop) = &*self.0.creating_torrent.lock() {
            stop.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sharing_ends_at_the_ratio_or_the_time() {
        let hour = Duration::from_secs(3600);
        let mut c = Connection::default();
        assert!(shared_enough(&c, 0, 100, Duration::ZERO), "off by default");
        c.torrent_seed_ratio = 1.5;
        assert!(!shared_enough(&c, 149, 100, hour));
        assert!(shared_enough(&c, 150, 100, Duration::ZERO));
        c.torrent_seed_minutes = 60;
        assert!(!shared_enough(&c, 0, 100, hour / 2));
        assert!(shared_enough(&c, 0, 100, hour));
        c.torrents_enabled = false;
        assert!(shared_enough(&c, 0, 100, Duration::ZERO));
        // Switched on without a ratio: only the time ends it.
        let mut c = Connection {
            torrent_seeding: Some(true),
            ..Default::default()
        };
        assert!(!shared_enough(&c, 10_000, 100, hour));
        c.torrent_seed_minutes = 30;
        assert!(shared_enough(&c, 0, 100, hour));
        c.torrent_seed_minutes = 0;
        c.torrent_seeding = Some(false);
        c.torrent_seed_ratio = 2.0;
        assert!(shared_enough(&c, 0, 100, Duration::ZERO));
    }

    #[test]
    fn uploads_add_up_over_restarts() {
        let mut share = Share::new(StoredShare {
            uploaded: 500,
            ..Default::default()
        });
        assert_eq!((share.count(100), share.count(150)), (100, 50));
        // The session began again.
        assert_eq!(share.count(30), 30);
        assert_eq!(share.stored.uploaded, 680);
    }

    #[test]
    fn magnets_name_the_torrent_and_its_trackers() {
        assert_eq!(
            magnet("ab12", "My film & more", &["udp://t.example:1/a".into()]),
            "magnet:?xt=urn:btih:ab12&dn=My%20film%20%26%20more&tr=udp%3A%2F%2Ft.example%3A1%2Fa"
        );
    }
}

//! Sharing complete torrents: finished downloads up to the limit set in Settings › Connection ›
//! Torrents, and torrents created here ("Create torrent") until the user stops them.
//!
//! A shared torrent is simply kept in the torrent session. Sharing ends when Prism closes: a
//! finished torrent isn't loaded again at the next start (see `Core::torrents_to_keep`).

use super::Core;
use crate::events::{CoreEvent, SharedTorrent};
use crate::model::{ItemKind, Status, now_ms};
use crate::settings::Connection;
use anyhow::{Context, Result, anyhow, ensure};
use prism_torrent::{TorrentSource, TorrentState, create};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// The largest `.torrent` file written: "Add torrent" doesn't read larger ones.
const MAX_TORRENT_FILE: usize = 16 << 20;

/// A torrent kept in the session to share it.
#[derive(Debug, Clone)]
pub(crate) struct Share {
    pub name: String,
    /// The download it came from; `None` for a torrent created here, which has no limit.
    pub item_id: Option<String>,
    pub since: Instant,
}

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
    !c.torrents_enabled
        || c.torrent_seed_ratio <= 0.0
        || uploaded as f64 >= size as f64 * c.torrent_seed_ratio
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
                    name: s.name,
                    item_id: s.item_id,
                    size: p.total,
                    uploaded: p.uploaded,
                    upload_speed: p.upload_speed,
                    peers: p.peers,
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
            .any(|s| s.item_id.as_deref() == Some(id))
    }

    /// A download is complete and its torrent stays in the session.
    pub(crate) fn start_sharing(&self, info_hash: &str, item_id: &str, path: &Path) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        tracing::info!("connection: sharing a finished torrent (id {item_id})");
        self.add_share(info_hash, name, Some(item_id.to_string()));
    }

    fn add_share(&self, info_hash: &str, name: String, item_id: Option<String>) {
        self.0.sharing.lock().insert(
            info_hash.to_string(),
            Share {
                name,
                item_id,
                since: Instant::now(),
            },
        );
        self.emit(CoreEvent::Sharing(self.shared_torrents()));
    }

    /// Ends sharing a torrent: it leaves the session, its files stay.
    pub async fn stop_sharing(&self, info_hash: &str) {
        // Whoever takes it out of the list also takes it out of the session.
        if self.0.sharing.lock().remove(info_hash).is_none() {
            return;
        }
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
            .find(|(_, s)| s.item_id.as_deref() == Some(id))
            .map(|(h, _)| h.clone());
        if let Some(hash) = hash {
            self.stop_sharing(&hash).await;
        }
    }

    /// Torrents were turned off; the session closes the torrents itself.
    pub(crate) fn forget_shares(&self) {
        let had = !std::mem::take(&mut *self.0.sharing.lock()).is_empty();
        if had {
            self.emit(CoreEvent::Sharing(Vec::new()));
        }
    }

    /// Ends what has been shared enough, and reports the rest.
    pub(crate) async fn sharing_tick(&self) {
        let shares = self.0.sharing.lock().clone();
        let Some(engine) = self.0.torrent.get().filter(|_| !shares.is_empty()) else {
            return;
        };
        let c = self.settings().connection;
        for (hash, share) in shares {
            let over = match engine.progress(&hash) {
                None => Some("it left the session"),
                Some(p) if p.state == TorrentState::Error => Some("its files can't be read"),
                Some(p) => match &share.item_id {
                    None => None,
                    Some(id) => {
                        let gone = self.item(id).is_none_or(|i| {
                            i.trashed || i.kind != ItemKind::Torrent || i.status == Status::Failed
                        });
                        if gone {
                            Some("its download is gone or failed")
                        } else if shared_enough(&c, p.uploaded, p.total, share.since.elapsed()) {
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
        self.add_share(&hash, content.name.clone(), None);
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
    }

    #[test]
    fn magnets_name_the_torrent_and_its_trackers() {
        assert_eq!(
            magnet("ab12", "My film & more", &["udp://t.example:1/a".into()]),
            "magnet:?xt=urn:btih:ab12&dn=My%20film%20%26%20more&tr=udp%3A%2F%2Ft.example%3A1%2Fa"
        );
    }
}

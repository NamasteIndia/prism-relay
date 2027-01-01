//! Torrents and magnet links: they are downloads of the list like the others, run by prism-torrent.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use prism_engine::{
    DownloadHandle, DownloadRequest, RelayConfig, TcpTunnel, Url, start_tcp_tunnel, tunnel_check,
};
use prism_torrent::{
    StallWatch, TorrentEngine, TorrentMeta, TorrentProgress, TorrentSource, TorrentState,
};
use tokio::sync::Notify;

use crate::core::{Inner, State};
use crate::store::{Item, Status, Torrent, Wish};

/// Torrents that download at the same time. Shared ones don't count.
const AT_ONCE: usize = 3;

/// Far above what `.torrent` files have.
const MOST: u64 = 32 << 20;

/// Ends a download nobody waits for any more, such as when its torrent was paused.
struct CancelOnDrop(DownloadHandle);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel(true);
    }
}

/// How peers are reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Route {
    Direct,
    Relay(RelayConfig),
    /// The V2Ray engine's port on this phone.
    Device(u16),
}

/// The running BitTorrent session.
pub(crate) struct Session {
    engine: Arc<TorrentEngine>,
    route: Route,
    /// Leads to the relay while it is in use.
    tunnel: Option<TcpTunnel>,
}

/// A torrent that runs now.
#[derive(Default)]
pub(crate) struct Run {
    /// Asks it to stop.
    pub stop: Arc<Notify>,
    pub now: Option<TorrentProgress>,
    /// It was taken off the list: what it was, and whether its files go too once the session has let go of it.
    pub gone: Option<(Torrent, bool)>,
}

/// Whether `url` leads to a torrent instead of a file.
pub(crate) fn is_torrent(url: &Url) -> bool {
    url.scheme() == "magnet" || url.path().to_ascii_lowercase().ends_with(".torrent")
}

/// What a magnet link calls its torrent. An error when it names none.
pub(crate) fn magnet_name(url: &Url) -> Result<String, String> {
    let mut name = None;
    let mut hash = None;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "dn" if !v.trim().is_empty() => name = Some(v.trim().to_owned()),
            // In hexadecimal, or in base 32.
            "xt" => {
                hash = hash.or_else(|| {
                    v.strip_prefix("urn:btih:")
                        .filter(|h| matches!(h.len(), 40 | 32))
                        .map(str::to_owned)
                });
            }
            _ => {}
        }
    }
    let hash = hash.ok_or("notALink")?;
    Ok(name.unwrap_or(hash))
}

/// Deletes a torrent's files, and the folders that are empty then. Anything else in them stays.
pub(crate) fn delete_files(downloads: &Path, t: &Torrent) {
    for file in &t.files {
        let _ = std::fs::remove_file(downloads.join(file));
        for folder in file.ancestors().skip(1).filter(|f| *f != Path::new("")) {
            let _ = std::fs::remove_dir(downloads.join(folder));
        }
    }
}

impl State {
    pub(crate) fn route(&self) -> Route {
        let s = &self.saved.settings;
        match (s.relay(), self.device) {
            (Some(relay), _) if s.torrent_relay => Route::Relay(relay),
            (_, Some(port)) => Route::Device(port),
            _ => Route::Direct,
        }
    }

    /// Whether another entry of the list is the same torrent. With `unfinished`, only one that still needs the session.
    fn has_twin(&self, id: &str, hash: &str, unfinished: bool) -> bool {
        self.saved.items.iter().any(|i| {
            i.id != id
                && (!unfinished || i.status != Status::Done)
                && i.torrent
                    .as_ref()
                    .and_then(|t| t.hash.as_ref())
                    .is_some_and(|h| h.eq_ignore_ascii_case(hash))
        })
    }

    /// Asks every torrent to stop. They start again once all have, by the new route.
    pub(crate) fn restart_torrents(&mut self) {
        self.rerouting = !self.torrents.is_empty();
        for run in self.torrents.values() {
            run.stop.notify_one();
        }
        for i in &mut self.saved.items {
            if i.torrent.is_some() && i.status == Status::Running {
                i.status = Status::Waiting;
            }
        }
    }
}

impl Inner {
    /// Starts waiting torrents, the oldest first, and the shared ones.
    pub(crate) fn fill_torrents(self: &Arc<Self>, st: &mut State) {
        if !st.allowed || st.rerouting && !st.torrents.is_empty() {
            return;
        }
        st.rerouting = false;
        let mut room = AT_ONCE.saturating_sub(
            st.saved
                .items
                .iter()
                .filter(|i| i.status == Status::Running && st.torrents.contains_key(&i.id))
                .count(),
        );
        let start: Vec<String> = st
            .saved
            .items
            .iter()
            .rev()
            .filter(|i| {
                i.torrent.is_some()
                    && !st.torrents.contains_key(&i.id)
                    && st.waits_for(i).is_none()
                    && match i.status {
                        Status::Sharing => true,
                        Status::Waiting if room > 0 => {
                            room -= 1;
                            true
                        }
                        _ => false,
                    }
            })
            .map(|i| i.id.clone())
            .collect();
        for id in &start {
            if let Some(i) = st.item(id) {
                if i.status == Status::Sharing && !i.path.as_ref().is_some_and(|p| p.exists()) {
                    // librqbit would create the missing files again.
                    i.status = Status::Done;
                    continue;
                }
                if i.status == Status::Waiting {
                    i.status = Status::Running;
                }
                i.error = None;
            }
            let run = Run::default();
            tokio::spawn(self.clone().torrent(id.clone(), run.stop.clone()));
            st.torrents.insert(id.clone(), run);
        }
        if !start.is_empty() {
            self.save(st);
        }
    }

    /// One torrent from its start until it is done or has to stop.
    async fn torrent(self: Arc<Self>, id: String, stop: Arc<Notify>) {
        let result = tokio::select! {
            r = self.carry(&id) => Some(r),
            () = stop.notified() => None,
        };
        let (hash, goes_on) = {
            let mut st = self.lock();
            // Taken off the list while it ran: only the run still knows which one it was.
            let gone = st
                .torrents
                .get(&id)
                .and_then(|r| r.gone.as_ref()?.0.hash.clone());
            let item = st.item(&id);
            let hash = item
                .as_ref()
                .and_then(|i| i.torrent.as_ref()?.hash.clone())
                .or(gone);
            // Paused or waiting; else the session has nothing more to do with it.
            let goes_on =
                item.is_some_and(|i| i.status != Status::Done) && !matches!(result, Some(Ok(())));
            // Another entry goes on with it.
            let hash = hash.filter(|h| !st.has_twin(&id, h, true));
            (hash, goes_on)
        };
        let engine = self.session.lock().await.as_ref().map(|s| s.engine.clone());
        if let (Some(engine), Some(hash)) = (engine, hash) {
            let _ = if goes_on {
                engine.pause(&hash).await
            } else {
                engine.remove(&hash, false).await
            };
        }
        let mut st = self.lock();
        if let Some((t, true)) = st.torrents.remove(&id).and_then(|r| r.gone)
            && !t.hash.as_ref().is_some_and(|h| st.has_twin(&id, h, false))
        {
            delete_files(&self.downloads, &t);
        }
        if let Some(i) = st.item(&id) {
            match result {
                Some(Ok(())) => i.status = Status::Done,
                Some(Err(e)) => {
                    tracing::warn!("a torrent failed: {e}");
                    i.status = Status::Failed;
                    i.error = Some(e);
                }
                None => {}
            }
        }
        self.save(&mut st);
        self.fill(&mut st);
    }

    /// Runs a torrent until it is done, with the sharing that follows. Dropped when it has to stop.
    async fn carry(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let text = |e: anyhow::Error| format!("{e:#}");
        let engine = self.session().await?;
        let (url, known, wish) = {
            let mut st = self.lock();
            let i = st.item(id).ok_or("removed")?;
            (
                i.url.clone(),
                i.torrent.clone().unwrap_or_default(),
                i.wish.clone(),
            )
        };
        let hash = match known.hash.filter(|h| engine.is_managed(h)) {
            Some(hash) => hash,
            None => {
                let source = self.source(&url, known.file.as_deref(), wish).await?;
                let meta = engine.layout(&source).await.map_err(text)?;
                self.found(id, meta)?;
                engine
                    .add(&source, &self.downloads, None, false)
                    .await
                    .map_err(text)?
            }
        };
        // What earlier sessions gave away.
        let before = known.uploaded;
        let mut stall = StallWatch::new(Instant::now());
        let mut seconds = 0u32;
        loop {
            let p = engine.progress(&hash).ok_or("the torrent is gone")?;
            match p.state {
                TorrentState::Error => {
                    return Err(p.error.unwrap_or_else(|| "the torrent failed".into()));
                }
                // As the session loads it, or after its files were checked.
                TorrentState::Paused => {
                    let _ = engine.resume(&hash).await;
                }
                _ => {}
            }
            if stall.check(Instant::now(), &p) {
                tracing::info!("a torrent stands still; connecting to its peers again");
                let _ = engine.restart(&hash).await;
            }
            if self.progress(id, &p, before, seconds % 5 == 0) {
                return Ok(());
            }
            seconds += 1;
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    /// Notes how far a torrent is. True when there is nothing left to do.
    fn progress(self: &Arc<Self>, id: &str, p: &TorrentProgress, before: u64, save: bool) -> bool {
        let mut st = self.lock();
        let (share, percent) = {
            let s = &st.saved.settings;
            (s.share, u64::from(s.share_percent))
        };
        if let Some(run) = st.torrents.get_mut(id) {
            run.now = Some(p.clone());
        }
        let Some(i) = st.item(id) else { return true };
        // While the files are checked after a start, less is known than before.
        if p.state != TorrentState::Initializing {
            i.downloaded = p.downloaded;
        }
        if p.total > 0 {
            i.total = Some(p.total);
        }
        let uploaded = before + p.uploaded;
        if let Some(t) = &mut i.torrent {
            t.uploaded = uploaded;
        }
        let mut done = false;
        let mut shares = false;
        let mut changed = save;
        if p.finished && p.state != TorrentState::Initializing {
            done = !share || uploaded * 100 >= p.total * percent;
            if !done && i.status == Status::Running {
                i.status = Status::Sharing;
                shares = true;
                changed = true;
            }
        }
        // Other rules hold for sharing than for downloading.
        if shares && st.item(id).is_some_and(|i| i.status == Status::Sharing) {
            let waits = st
                .saved
                .items
                .iter()
                .find(|i| i.id == id)
                .is_some_and(|i| st.waits_for(i).is_some());
            if waits {
                st.stop(id);
            }
        }
        if changed {
            self.save(&mut st);
        }
        if shares {
            // It no longer takes the place of one that waits.
            self.fill(&mut st);
        }
        done
    }

    /// The metadata is there: names, sizes and files.
    fn found(&self, id: &str, meta: TorrentMeta) -> Result<(), String> {
        let mut st = self.lock();
        let twice = st.saved.items.iter().any(|i| {
            i.id != id
                && i.status != Status::Done
                && i.torrent.as_ref().and_then(|t| t.hash.as_ref()) == Some(&meta.info_hash)
        });
        if twice {
            return Err("This torrent is in the list already.".into());
        }
        let i = st.item(id).ok_or("removed")?;
        let path = prism_torrent::content_path(&self.downloads, &meta);
        let inside = match path.strip_prefix(&self.downloads) {
            Ok(folder) if meta.files.len() >= 2 => folder.to_path_buf(),
            _ => PathBuf::new(),
        };
        let t = i.torrent.get_or_insert_default();
        t.files = meta.files.iter().map(|f| inside.join(&f.path)).collect();
        t.hash = Some(meta.info_hash);
        // They were for the .torrent file's site.
        i.wish.cookies = None;
        i.name = meta.name;
        i.total = Some(meta.total_size);
        i.path = Some(path);
        self.save(&mut st);
        Ok(())
    }

    async fn source(
        &self,
        url: &str,
        file: Option<&Path>,
        wish: Wish,
    ) -> Result<TorrentSource, String> {
        if let Some(file) = file {
            let bytes = tokio::fs::read(file).await.map_err(|e| e.to_string())?;
            return Ok(TorrentSource::File(bytes));
        }
        let parsed = Url::parse(url).map_err(|e| e.to_string())?;
        if parsed.scheme() == "magnet" {
            return Ok(TorrentSource::Url(url.to_owned()));
        }
        tracing::info!(
            "connection: downloading a .torrent file from {}",
            parsed.host_str().unwrap_or_default()
        );
        // As any other download, so that the relay, its strict mode and the site's cookies count.
        let dir = self.torrents_dir.join("links");
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|e| e.to_string())?;
        let mut req = DownloadRequest::new(parsed, dir);
        req.destination.file_name = Some(format!("{}.torrent", uuid::Uuid::new_v4()));
        req.direct = wish.direct;
        req.cookies = wish.cookies;
        req.referer = wish.referer;
        req.user_agent = wish.user_agent;
        let run = CancelOnDrop(self.engine.start(req, None, vec![]));
        let done = run.0.wait().await.map_err(|e| e.user_message())?;
        let bytes = if done.size > MOST {
            Err("the file is too large".to_owned())
        } else {
            tokio::fs::read(&done.path).await.map_err(|e| e.to_string())
        };
        let _ = tokio::fs::remove_file(&done.path).await;
        Ok(TorrentSource::File(bytes?))
    }

    /// The BitTorrent session by the route that is wanted now.
    async fn session(&self) -> Result<Arc<TorrentEngine>, String> {
        let mut session = self.session.lock().await;
        let (route, limit, keep) = {
            let st = self.lock();
            let keep: Vec<String> = st
                .saved
                .items
                .iter()
                .filter(|i| i.status != Status::Done)
                .filter_map(|i| i.torrent.as_ref()?.hash.clone())
                .collect();
            (st.route(), (st.rate, st.saved.settings.speed_limit), keep)
        };
        if let Some(s) = session.as_ref().filter(|s| s.route == route) {
            return Ok(s.engine.clone());
        }
        if let Some(old) = session.take() {
            old.end().await;
        }
        let (proxy, tunnel, by) = match &route {
            Route::Direct => (None, None, "directly"),
            Route::Device(port) => (
                Some(format!("socks5://127.0.0.1:{port}")),
                None,
                "through the V2Ray server",
            ),
            Route::Relay(relay) => {
                tunnel_check(relay, &[]).await.map_err(|e| e.to_string())?;
                let t = start_tcp_tunnel(relay)
                    .await
                    .map_err(|e| e.user_message())?;
                (
                    Some(format!("socks5://{}", t.addr())),
                    Some(t),
                    "through the relay",
                )
            }
        };
        tracing::info!(
            "connection: torrents connect to trackers and peers {by}, and ask the DHT network directly"
        );
        let engine = TorrentEngine::start(
            &self.torrents_dir,
            self.downloads.clone(),
            &|hash| keep.iter().any(|k| k.eq_ignore_ascii_case(hash)),
            proxy,
        )
        .await
        .map_err(|e| format!("{e:#}"))?;
        engine.set_limits(limit.0, limit.1);
        let engine = Arc::new(engine);
        *session = Some(Session {
            engine: engine.clone(),
            route,
            tunnel,
        });
        Ok(engine)
    }

    /// Ends the session, once no torrent runs. The next one starts it again.
    pub(crate) async fn end_session(&self) {
        if let Some(s) = self.session.lock().await.take() {
            s.end().await;
        }
    }

    /// Files and torrents have a limiter each: while both download, each gets half of what the user allows.
    pub(crate) fn share_limit(self: &Arc<Self>, st: &mut State) {
        let all = st.saved.settings.speed_limit;
        let torrents = st
            .saved
            .items
            .iter()
            .any(|i| i.status == Status::Running && st.torrents.contains_key(&i.id));
        let rate = if torrents && !st.runs.is_empty() {
            all.div_ceil(2)
        } else {
            all
        };
        if (st.rate, st.uploads) == (rate, all) {
            return;
        }
        (st.rate, st.uploads) = (rate, all);
        self.engine.global_limiter().set_rate(rate);
        let me = self.clone();
        tokio::spawn(async move {
            if let Some(s) = me.session.lock().await.as_ref() {
                // Read only now, or an earlier change could come last.
                let (down, up) = {
                    let st = me.lock();
                    (st.rate, st.uploads)
                };
                s.engine.set_limits(down, up);
            }
        });
    }

    /// Lets go of a torrent that was taken off the list, and deletes its files when `delete`.
    pub(crate) fn forget_torrent(self: &Arc<Self>, st: &mut State, item: Item, delete: bool) {
        let t = item.torrent.unwrap_or_default();
        if let Some(file) = &t.file {
            let _ = std::fs::remove_file(file);
        }
        if let Some(run) = st.torrents.get_mut(&item.id) {
            run.gone = Some((t, delete));
            run.stop.notify_one();
            return;
        }
        // The same torrent can be there twice, when it was added again after it had finished.
        let twin = |unfinished| {
            t.hash
                .as_ref()
                .is_some_and(|h| st.has_twin(&item.id, h, unfinished))
        };
        let (keep, delete) = (twin(true), delete && !twin(false));
        let me = self.clone();
        tokio::spawn(async move {
            if !keep && let (Some(s), Some(hash)) = (me.session.lock().await.as_ref(), &t.hash) {
                let _ = s.engine.remove(hash, false).await;
            }
            if delete {
                delete_files(&me.downloads, &t);
            }
        });
    }
}

impl Session {
    async fn end(self) {
        self.engine.shutdown().await;
        if let Some(t) = self.tunnel {
            t.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magnets_are_read() {
        let hash = "c9e15763f722f23e98a29decdfae341b98d53056";
        let url = |t: &str| Url::parse(t).unwrap();
        let m = url(&format!("magnet:?xt=urn:btih:{hash}&dn=Some+film%20x"));
        assert!(is_torrent(&m));
        assert_eq!(magnet_name(&m).unwrap(), "Some film x");
        assert_eq!(
            magnet_name(&url(&format!("magnet:?xt=urn:btih:{hash}"))).unwrap(),
            hash
        );
        assert!(magnet_name(&url("magnet:?dn=nothing")).is_err());
        assert!(is_torrent(&url("https://a.test/x.TORRENT?k=1")));
        assert!(!is_torrent(&url("https://a.test/x.zip?f=.torrent")));
    }

    #[test]
    fn only_its_own_files_are_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let at = |p: &str| dir.path().join(p);
        std::fs::create_dir_all(at("Album/cd1")).unwrap();
        std::fs::create_dir_all(at("Film/extra")).unwrap();
        for f in ["Album/cd1/a", "Album/mine", "Film/extra/b"] {
            std::fs::write(at(f), "x").unwrap();
        }
        let t = Torrent {
            files: vec!["Album/cd1/a".into(), "Film/extra/b".into()],
            ..Default::default()
        };
        delete_files(dir.path(), &t);
        assert!(!at("Album/cd1").exists());
        assert!(at("Album/mine").exists());
        assert!(!at("Film").exists());
        assert!(dir.path().exists());
    }
}

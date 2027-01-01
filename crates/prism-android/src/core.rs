//! The list of downloads and the engine that runs them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use prism_engine::{
    Carried, DownloadEvent, DownloadHandle, DownloadRequest, Engine, EngineConfig, EngineError,
    MediaRequest, ProxyConfig, SegmentStatus, Url, filename, take_traffic,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use tokio::sync::broadcast::error::RecvError;

use crate::device::Device;
use crate::relay;
use crate::shield::Shield;
use crate::store::{Item, Saved, Settings, Status, Torrent, Wish};
use crate::torrents::{self, Run, Session};
use crate::v2ray;

/// Downloads that run at the same time.
const AT_ONCE: usize = 3;

/// How often a running download's progress is made safe against the app being ended.
const CHECKPOINT: Duration = Duration::from_secs(3);

/// Shown for a video stream while strict mode is on.
const STREAM_IN_STRICT_MODE: &str = "The relay can't carry video streams, and strict mode allows no direct connection. Turn strict mode off, or turn off the relay for this download.";

/// The relay's Worker, which the tutorial lets the user copy into Cloudflare.
const WORKER: &str = include_str!("../../../relay/cloudflare-worker.js");

/// Hours of relay traffic that are kept: the app shows a week.
const HOURS: u64 = 8 * 24;

pub(crate) struct State {
    pub(crate) saved: Saved,
    /// The running ones, by item. A paused one stays until the engine has let go of its file.
    pub(crate) runs: HashMap<String, DownloadHandle>,
    /// Between `run` and `hold`.
    pub(crate) allowed: bool,
    /// The torrents that run.
    pub(crate) torrents: HashMap<String, Run>,
    /// Torrents have to stop before they start again by another route.
    pub(crate) rerouting: bool,
    /// Bytes a second that files may use, and that torrents may, each by itself; 0 is no limit.
    pub(crate) rate: u64,
    /// The same for what torrents upload.
    pub(crate) uploads: u64,
    /// The port of the V2Ray engine while the whole device goes through it. The app's own connections don't get there
    /// by themselves: it is left out of its own tunnel.
    pub(crate) device: Option<u16>,
    /// The network has no data limit, as far as Android told.
    wifi: bool,
    /// The phone is charging.
    charging: bool,
    /// It is night, by the user's times.
    night: bool,
}

pub(crate) struct Inner {
    pub(crate) engine: Engine,
    pub(crate) downloads: PathBuf,
    file: PathBuf,
    state: Mutex<State>,
    /// Where the BitTorrent session keeps what it knows.
    pub(crate) torrents_dir: PathBuf,
    pub(crate) session: tokio::sync::Mutex<Option<Session>>,
}

/// The app's downloads.
pub struct Core {
    rt: Runtime,
    inner: Arc<Inner>,
    shield: Shield,
    device: Device,
}

fn engine_config(s: &Settings, device: Option<u16>) -> EngineConfig {
    let standard = EngineConfig::default();
    EngineConfig {
        default_connections: match s.connections {
            0 => standard.default_connections,
            n => n,
        },
        // A phone: half of what the Windows app keeps in memory.
        memory_budget: 32 << 20,
        default_proxy: device.map_or(ProxyConfig::None, |port| ProxyConfig::Socks5 {
            url: format!("socks5://127.0.0.1:{port}"),
            username: None,
            password: None,
        }),
        relay: s.relay(),
        ..standard
    }
}

impl Core {
    /// Loads the list from `data`; files go to `downloads`.
    pub fn new(data: PathBuf, downloads: PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir_all(&data)?;
        let file = data.join("downloads.json");
        let saved = Saved::load(&file);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .enable_all()
            .build()?;
        let engine = Engine::new(engine_config(&saved.settings, None));
        engine.global_limiter().set_rate(saved.settings.speed_limit);
        Ok(Self {
            shield: Shield::new(data.join("filters")),
            device: Device::default(),
            rt,
            inner: Arc::new(Inner {
                engine,
                downloads,
                file,
                torrents_dir: data.join("torrents"),
                session: tokio::sync::Mutex::new(None),
                state: Mutex::new(State {
                    rate: saved.settings.speed_limit,
                    uploads: saved.settings.speed_limit,
                    saved,
                    runs: HashMap::new(),
                    allowed: false,
                    torrents: HashMap::new(),
                    rerouting: false,
                    device: None,
                    wifi: true,
                    charging: true,
                    night: true,
                }),
            }),
        })
    }

    /// Answers one request of the Kotlin side: `{"do": "add", "url": "…"}`. The answer is an object, with
    /// `error` when it didn't work. `check`, `checkAll` and `filters` wait for the network, `hold` for the files: not for the
    /// main thread.
    pub fn call(&self, request: &str) -> String {
        let answer = match serde_json::from_str::<Value>(request) {
            Ok(v) => self.answer(&v),
            Err(e) => Err(e.to_string()),
        };
        answer.unwrap_or_else(|e| json!({ "error": e })).to_string()
    }

    fn answer(&self, v: &Value) -> Result<Value, String> {
        let text = |k: &str| v[k].as_str().unwrap_or_default();
        // Starting a download needs the runtime.
        let _rt = self.rt.enter();
        match text("do") {
            "state" => return Ok(self.state()),
            "settings" => {
                return serde_json::to_value(&self.inner.lock().saved.settings)
                    .map_err(|e| e.to_string());
            }
            "saveSettings" => {
                // What isn't named stays as it is.
                let mut all = serde_json::to_value(&self.inner.lock().saved.settings)
                    .map_err(|e| e.to_string())?;
                for (k, v) in v["settings"].as_object().into_iter().flatten() {
                    all[k] = v.clone();
                }
                self.save_settings(serde_json::from_value(all).map_err(|e| e.to_string())?);
            }
            "check" => {
                let cfg = self.inner.engine.config();
                let c = self
                    .rt
                    .block_on(relay::check(&cfg, text("url"), text("key")));
                return serde_json::to_value(c).map_err(|e| e.to_string());
            }
            "checkAll" => {
                let cfg = self.inner.engine.config();
                let urls: Vec<String> =
                    serde_json::from_value(v["urls"].clone()).map_err(|e| e.to_string())?;
                let all = self.rt.block_on(relay::check_all(&cfg, urls, text("key")));
                return Ok(json!({ "checks": all }));
            }
            "add" => {
                let wish = Wish::deserialize(v).map_err(|e| e.to_string())?;
                let id = match v["file"].as_str() {
                    Some(file) => self.add_torrent_file(file.into(), text("name"), wish),
                    None => self.add(text("url"), text("name"), wish)?,
                };
                return Ok(json!({ "id": id }));
            }
            "limit" => self
                .inner
                .limit(text("id"), v["bytes"].as_u64().unwrap_or(0)),
            "conditions" => self.inner.conditions(
                v["wifi"] == true,
                v["charging"] == true,
                v["night"] != false,
            ),
            "servers" => return Ok(self.servers()),
            "addServers" => return self.add_servers(text("text")),
            "removeServer" => self.remove_server(v["n"].as_u64().unwrap_or(u64::MAX) as usize),
            "connect" => {
                let fd = v["fd"].as_i64().and_then(|n| i32::try_from(n).ok());
                let port = self.connect(text("engine"), fd.ok_or("no fd")?)?;
                return Ok(json!({ "port": port }));
            }
            "disconnect" => {
                self.device.stop();
                self.use_device(None);
            }
            "device" => return Ok(self.device.state()),
            "filters" => {
                let cfg = self.inner.engine.config();
                self.rt.block_on(self.shield.refresh(&cfg));
                return Ok(self.shield.state());
            }
            "block" => {
                let found = self.shield.block(
                    text("url"),
                    text("page"),
                    text("type"),
                    v["ads"] == true,
                    v["trackers"] == true,
                );
                return Ok(json!({ "block": found }));
            }
            "hide" => {
                let list = |k: &str| -> Vec<String> {
                    serde_json::from_value(v[k].clone()).unwrap_or_default()
                };
                let css = self
                    .shield
                    .hide(text("url"), &list("classes"), &list("ids"));
                return Ok(json!({ "css": css }));
            }
            "worker" => return Ok(json!({ "code": WORKER })),
            "clean" => return Ok(json!({ "url": crate::shield::clean(text("url")) })),
            "pause" => self.inner.pause(text("id")),
            "resume" => self.inner.resume(text("id")),
            "remove" => self.inner.remove(text("id"), v["deleteFile"] == true),
            "run" => self.inner.run(),
            "hold" => self.hold(),
            other => return Err(format!("unknown request {other:?}")),
        }
        Ok(json!({}))
    }

    /// Adds a link; it waits until downloads may run.
    fn add(&self, url: &str, name: &str, wish: Wish) -> Result<String, String> {
        let url = Url::parse(url.trim()).map_err(|_| "notALink".to_string())?;
        let torrent = torrents::is_torrent(&url);
        let mut name = name.trim().to_owned();
        if url.scheme() == "magnet" {
            name = torrents::magnet_name(&url)?;
        } else if !matches!(url.scheme(), "http" | "https" | "ftp" | "ftps")
            || url.host_str().is_none()
        {
            return Err("notALink".into());
        }
        let name = Some(name)
            .filter(|n| !n.is_empty())
            .or_else(|| filename::name_from_url(&url))
            .or_else(|| url.host_str().map(str::to_owned))
            .unwrap_or_default();
        Ok(self.insert(url.into(), name, torrent.then(Torrent::default), wish))
    }

    /// Adds the torrent of a `.torrent` file in the app's own folder, which goes with it.
    fn add_torrent_file(&self, file: PathBuf, name: &str, wish: Wish) -> String {
        let torrent = Torrent {
            file: Some(file),
            ..Default::default()
        };
        self.insert(String::new(), name.to_owned(), Some(torrent), wish)
    }

    fn insert(&self, url: String, name: String, torrent: Option<Torrent>, wish: Wish) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let mut st = self.inner.lock();
        st.saved.items.insert(
            0,
            Item {
                id: id.clone(),
                url,
                name,
                status: Status::Waiting,
                downloaded: 0,
                total: None,
                path: None,
                error: None,
                relayed: false,
                colo: None,
                region: String::new(),
                resume: None,
                torrent,
                wish,
            },
        );
        self.inner.save(&mut st);
        self.inner.fill(&mut st);
        id
    }

    fn save_settings(&self, s: Settings) {
        let mut st = self.inner.lock();
        self.inner
            .engine
            .update_config(engine_config(&s, st.device));
        let route = st.route();
        st.saved.settings = s;
        if st.route() != route {
            st.restart_torrents();
        }
        self.inner.rules(&mut st);
    }

    /// From now on downloads and torrents connect through the V2Ray engine at this port, or no longer.
    fn use_device(&self, port: Option<u16>) {
        let mut st = self.inner.lock();
        if st.device == port {
            return;
        }
        let route = st.route();
        st.device = port;
        self.inner
            .engine
            .update_config(engine_config(&st.saved.settings, port));
        if st.route() != route {
            st.restart_torrents();
        }
        // Running downloads keep the connections they have: they start again by the new way.
        st.restart_files();
        self.inner.save(&mut st);
        self.inner.fill(&mut st);
    }

    /// Starts the V2Ray engine for the tunnel Android opened as `fd`. Returns its port for programs on this phone.
    fn connect(&self, engine: &str, fd: i32) -> Result<u16, String> {
        let link = {
            let st = self.inner.lock();
            let s = &st.saved.settings;
            s.servers.get(s.server).cloned().ok_or("noServer")?
        };
        let port = self.device.start(&self.rt, engine.into(), link, fd)?;
        self.use_device(Some(port));
        Ok(port)
    }

    /// The servers without their links, which hold passwords.
    fn servers(&self) -> Value {
        let st = self.inner.lock();
        let s = &st.saved.settings;
        let list: Vec<Value> = s
            .servers
            .iter()
            .map(|link| match v2ray::parse(link) {
                Ok(s) => json!({ "name": s.name, "kind": s.kind, "address": s.address }),
                Err(e) => json!({ "name": e, "kind": "", "address": "" }),
            })
            .collect();
        json!({ "servers": list, "chosen": s.server })
    }

    /// Adds the servers in pasted text, and uses the first of them.
    fn add_servers(&self, text: &str) -> Result<Value, String> {
        let links = v2ray::links_in(text);
        if links.is_empty() {
            return Err("noLinks".into());
        }
        let mut st = self.inner.lock();
        let s = &mut st.saved.settings;
        let (mut added, mut why) = (0, None);
        for link in links {
            match v2ray::parse(&link) {
                Ok(_) if s.servers.contains(&link) => {
                    s.server = s.servers.iter().position(|l| *l == link).unwrap_or(0);
                    added += 1;
                }
                Ok(_) => {
                    s.servers.push(link);
                    if added == 0 {
                        s.server = s.servers.len() - 1;
                    }
                    added += 1;
                }
                Err(e) => why = Some(e),
            }
        }
        if added == 0 {
            return Err(why.unwrap_or_default());
        }
        self.inner.save(&mut st);
        Ok(json!({ "added": added }))
    }

    fn remove_server(&self, n: usize) {
        let mut st = self.inner.lock();
        let s = &mut st.saved.settings;
        if n < s.servers.len() {
            s.servers.remove(n);
            if s.server > n || s.server >= s.servers.len() {
                s.server = s.server.saturating_sub(1);
            }
            self.inner.save(&mut st);
        }
    }

    /// Stops every download and waits until their files are safe. They go on with the next `run`.
    fn hold(&self) {
        let runs: Vec<_> = {
            let mut st = self.inner.lock();
            st.allowed = false;
            for i in &mut st.saved.items {
                if i.status == Status::Running {
                    i.status = Status::Waiting;
                }
            }
            self.inner.save(&mut st);
            for t in st.torrents.values() {
                t.stop.notify_one();
            }
            st.runs.values().cloned().collect()
        };
        for r in &runs {
            r.request_pause();
        }
        self.rt.block_on(async {
            for _ in 0..100 {
                let ended = {
                    let st = self.inner.lock();
                    st.runs.is_empty() && st.torrents.is_empty()
                };
                if ended {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            self.inner.end_session().await;
        });
    }

    /// The list as the app shows it, with the running ones' progress. No key in it.
    fn state(&self) -> Value {
        let mut st = self.inner.lock();
        st.count();
        let mut speed = 0;
        let items: Vec<Value> = st
            .saved
            .items
            .iter()
            .map(|i| {
                let mut v = json!({
                    "id": i.id, "url": i.url, "name": i.name, "status": i.status,
                    "downloaded": i.downloaded, "total": i.total, "path": i.path,
                    "error": i.error, "relayed": i.relayed, "colo": i.colo,
                    "region": i.region, "limit": i.wish.limit, "waitsFor": st.waits_for(i),
                    "speed": 0, "connections": 0, "secondsLeft": null, "parts": [],
                    "torrent": i.torrent.is_some(), "uploaded": 0, "uploadSpeed": 0,
                });
                if let Some(t) = &i.torrent {
                    v["uploaded"] = t.uploaded.into();
                    if let Some(p) = st.torrents.get(&i.id).and_then(|r| r.now.as_ref()) {
                        speed += p.download_speed;
                        v["speed"] = p.download_speed.into();
                        v["uploadSpeed"] = p.upload_speed.into();
                        v["connections"] = p.peers.into();
                        v["secondsLeft"] = p.eta_secs.into();
                    }
                }
                if i.status == Status::Running
                    && let Some(run) = st.runs.get(&i.id)
                {
                    let s = run.snapshot();
                    speed += s.speed;
                    // Before the first answer the engine doesn't know yet what is on disk.
                    v["downloaded"] = s.downloaded.max(i.downloaded).into();
                    v["total"] = s.total.or(i.total).into();
                    v["speed"] = s.speed.into();
                    v["connections"] = s.active_connections.into();
                    v["secondsLeft"] = s.eta.map(|e| e.as_secs()).into();
                    v["parts"] = s
                        .segments
                        .iter()
                        .filter(|p| p.status == SegmentStatus::Active && p.end > p.start)
                        .take(32)
                        .map(|p| (p.pos - p.start) as f64 / (p.end - p.start) as f64)
                        .collect();
                }
                v
            })
            .collect();
        json!({
            "items": items,
            "speed": speed,
            "relayOn": st.saved.settings.relay().is_some(),
            "region": st.saved.settings.relay_region,
            "allowed": st.allowed,
            "carried": st.saved.carried.iter().map(|(h, b)| json!([h, b])).collect::<Vec<_>>(),
        })
    }
}

impl Inner {
    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn save(&self, st: &mut State) {
        st.count();
        if let Err(e) = st.saved.save(&self.file) {
            tracing::error!("the list can't be saved: {e}");
        }
    }

    fn run(self: &Arc<Self>) {
        let mut st = self.lock();
        st.allowed = true;
        self.fill(&mut st);
    }

    fn conditions(self: &Arc<Self>, wifi: bool, charging: bool, night: bool) {
        let mut st = self.lock();
        if (st.wifi, st.charging, st.night) != (wifi, charging, night) {
            (st.wifi, st.charging, st.night) = (wifi, charging, night);
            self.rules(&mut st);
        }
    }

    /// The rules or the phone's situation changed: what may no longer run waits, what may now starts.
    fn rules(self: &Arc<Self>, st: &mut State) {
        let wait: Vec<String> = st
            .saved
            .items
            .iter()
            .filter(|i| i.status == Status::Running && st.waits_for(i).is_some())
            .map(|i| i.id.clone())
            .collect();
        for id in wait {
            if let Some(i) = st.item(&id) {
                i.status = Status::Waiting;
            }
            st.stop(&id);
        }
        let sharing: Vec<String> = st
            .saved
            .items
            .iter()
            .filter(|i| i.status == Status::Sharing && st.waits_for(i).is_some())
            .map(|i| i.id.clone())
            .collect();
        for id in sharing {
            st.stop(&id);
        }
        self.save(st);
        self.fill(st);
    }

    fn limit(&self, id: &str, bytes: u64) {
        let mut st = self.lock();
        if let Some(run) = st.runs.get(id) {
            run.set_speed_limit(bytes);
        }
        if let Some(i) = st.item(id) {
            i.wish.limit = bytes;
            self.save(&mut st);
        }
    }

    fn pause(&self, id: &str) {
        let mut st = self.lock();
        if let Some(i) = st.item(id)
            && matches!(
                i.status,
                Status::Waiting | Status::Running | Status::Sharing
            )
        {
            i.status = match i.status {
                Status::Sharing => Status::Done,
                _ => Status::Paused,
            };
            st.stop(id);
            self.save(&mut st);
        }
    }

    fn resume(self: &Arc<Self>, id: &str) {
        let mut st = self.lock();
        if let Some(i) = st.item(id)
            && matches!(i.status, Status::Paused | Status::Failed)
        {
            i.status = Status::Waiting;
            i.error = None;
            self.save(&mut st);
            self.fill(&mut st);
        }
    }

    /// Takes a download off the list. Its unfinished file goes too; a finished one only with `delete`.
    fn remove(self: &Arc<Self>, id: &str, delete: bool) {
        let mut st = self.lock();
        let Some(at) = st.saved.items.iter().position(|i| i.id == id) else {
            return;
        };
        let item = st.saved.items.remove(at);
        if item.torrent.is_some() {
            let unfinished = !matches!(item.status, Status::Done | Status::Sharing);
            self.forget_torrent(&mut st, item, delete || unfinished);
            self.save(&mut st);
            return;
        }
        if let Some(run) = st.runs.get(id) {
            run.cancel(true);
        } else if let Some(r) = &item.resume {
            let _ = std::fs::remove_file(&r.part_path);
        }
        if delete && let Some(path) = &item.path {
            let _ = std::fs::remove_file(path);
        }
        self.save(&mut st);
    }

    /// Starts what waits and may run.
    pub(crate) fn fill(self: &Arc<Self>, st: &mut State) {
        self.fill_files(st);
        self.fill_torrents(st);
        self.share_limit(st);
    }

    /// Starts waiting downloads, the oldest first, while there is room.
    fn fill_files(self: &Arc<Self>, st: &mut State) {
        while st.allowed && st.runs.len() < AT_ONCE {
            let Some(at) = st.saved.items.iter().rposition(|i| {
                i.status == Status::Waiting
                    && i.torrent.is_none()
                    && !st.runs.contains_key(&i.id)
                    && st.waits_for(i).is_none()
            }) else {
                return;
            };
            let State { saved, runs, .. } = &mut *st;
            let item = &mut saved.items[at];
            let Ok(url) = Url::parse(&item.url) else {
                item.status = Status::Failed;
                continue;
            };
            let host = url.host_str().unwrap_or_default().to_owned();
            let relay = saved.settings.relay();
            let stream = item.is_stream();
            let carried =
                !item.wish.direct && relay.as_ref().is_some_and(|r| !r.allows_direct(&url));
            if stream && carried && saved.settings.relay_strict {
                // The Worker only carries files; strict mode allows nothing else.
                item.status = Status::Failed;
                item.error = Some(STREAM_IN_STRICT_MODE.into());
                continue;
            }
            item.status = Status::Running;
            item.error = None;
            item.relayed = carried && !stream;
            item.region = match item.relayed {
                true => saved.settings.relay_region.clone(),
                false => String::new(),
            };
            tracing::info!(
                "connection: downloading from {host}{}",
                if item.relayed {
                    " through the relay"
                } else {
                    ""
                }
            );
            let wish = item.wish.clone();
            let handle = if stream {
                let mut req = MediaRequest::new(url, self.downloads.clone());
                // No ffmpeg on a phone: the pieces are joined as they are.
                req.remux = false;
                req.cookies = wish.cookies;
                req.referer = wish.referer;
                req.user_agent = wish.user_agent;
                req.connections = wish.item_connections;
                req.speed_limit = wish.limit;
                self.engine.start_media(req, item.resume.clone(), vec![])
            } else {
                let mut req = DownloadRequest::new(url, self.downloads.clone());
                req.direct = wish.direct;
                req.cookies = wish.cookies;
                req.referer = wish.referer;
                req.user_agent = wish.user_agent;
                req.connections = wish.item_connections;
                req.speed_limit = wish.limit;
                self.engine.start(req, item.resume.clone(), vec![])
            };
            runs.insert(item.id.clone(), handle.clone());
            tokio::spawn(self.clone().follow(item.id.clone(), handle));
            self.save(st);
        }
    }

    /// Keeps an item up to date while its download runs.
    async fn follow(self: Arc<Self>, id: String, run: DownloadHandle) {
        let mut events = run.events();
        let mut listening = true;
        let mut tick = tokio::time::interval(CHECKPOINT);
        let ended = run.wait();
        tokio::pin!(ended);
        let result = loop {
            tokio::select! {
                r = &mut ended => break r,
                e = events.recv(), if listening => match e {
                    Ok(e) => self.event(&id, e),
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => listening = false,
                },
                _ = tick.tick() => {
                    if let Some(r) = run.checkpoint().await {
                        let mut st = self.lock();
                        if let Some(i) = st.item(&id) {
                            i.downloaded = r.downloaded();
                            i.total = r.total_size;
                            i.resume = Some(r);
                            self.save(&mut st);
                        }
                    }
                }
            }
        };
        // Events that came with the end, such as the name of a small file.
        while let Ok(e) = events.try_recv() {
            self.event(&id, e);
        }
        let mut st = self.lock();
        st.runs.remove(&id);
        if let Some(i) = st.item(&id) {
            match result {
                Ok(done) => {
                    i.status = Status::Done;
                    i.downloaded = done.size;
                    i.total = Some(done.size);
                    i.name = done
                        .path
                        .file_name()
                        .map_or_else(|| i.name.clone(), |n| n.to_string_lossy().into_owned());
                    i.path = Some(done.path);
                    i.resume = None;
                    i.wish.cookies = None;
                }
                Err(e) => {
                    if let Some(r) = run.resume_state() {
                        i.downloaded = r.downloaded();
                        i.resume = Some(r);
                    }
                    // Paused: whoever asked for it has set what happens next.
                    if !matches!(e, EngineError::Paused | EngineError::Cancelled) {
                        tracing::warn!("a download failed: {e}");
                        if matches!(
                            e,
                            EngineError::ValidatorMismatch | EngineError::InvalidResumeState { .. }
                        ) {
                            // Trying again starts over.
                            i.resume = None;
                            i.downloaded = 0;
                        }
                        i.status = Status::Failed;
                        i.error = Some(e.user_message());
                    }
                }
            }
        }
        self.save(&mut st);
        self.fill(&mut st);
    }

    fn event(&self, id: &str, e: DownloadEvent) {
        let mut st = self.lock();
        let Some(i) = st.item(id) else { return };
        match e {
            DownloadEvent::Probed(p) => {
                if i.resume.is_none() {
                    i.name = p.file_name;
                }
                i.total = p.size.or(i.total);
                i.relayed = p.via_proxy;
                i.colo = p.relay_colo;
            }
            DownloadEvent::RelayBypassed { reason } => {
                tracing::warn!("the relay couldn't carry a download, going on directly: {reason}");
                i.relayed = false;
                i.colo = None;
            }
            _ => return,
        }
        self.save(&mut st);
    }
}

impl State {
    /// Asks a download or torrent to stop; the caller has set what happens next.
    pub(crate) fn stop(&self, id: &str) {
        if let Some(run) = self.runs.get(id) {
            run.request_pause();
        }
        if let Some(run) = self.torrents.get(id) {
            run.stop.notify_one();
        }
    }

    /// Stops the running downloads; they go on with their next start.
    fn restart_files(&mut self) {
        for run in self.runs.values() {
            run.request_pause();
        }
        for i in &mut self.saved.items {
            if i.status == Status::Running && i.torrent.is_none() {
                i.status = Status::Waiting;
            }
        }
    }

    /// What a download that could run has to wait for.
    pub(crate) fn waits_for(&self, i: &Item) -> Option<&'static str> {
        let s = &self.saved.settings;
        if i.status == Status::Sharing {
            // Giving parts to others never uses up a data plan.
            return (!self.wifi).then_some("wifi");
        }
        if !matches!(i.status, Status::Waiting | Status::Running) {
            None
        } else if (s.wifi_only || i.wish.item_wifi_only) && !self.wifi {
            Some("wifi")
        } else if s.charging_only && !self.charging {
            Some("charging")
        } else if (s.night_only || i.wish.item_night_only) && !self.night {
            Some("night")
        } else {
            None
        }
    }

    /// Adds what the relay carried since the last call to this hour.
    fn count(&mut self) {
        let bytes: u64 = take_traffic()
            .iter()
            .filter(|m| matches!(m.what, Carried::Link | Carried::Torrent))
            .map(|m| m.received)
            .sum();
        if bytes > 0 {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() / 3600);
            *self.saved.carried.entry(now).or_default() += bytes;
            self.saved.carried.retain(|h, _| h + HOURS > now);
        }
    }

    pub(crate) fn item(&mut self, id: &str) -> Option<&mut Item> {
        self.saved.items.iter_mut().find(|i| i.id == id)
    }
}

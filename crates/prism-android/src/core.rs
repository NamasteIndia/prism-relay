//! The list of downloads and the engine that runs them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use prism_engine::{
    DownloadEvent, DownloadHandle, DownloadRequest, Engine, EngineConfig, EngineError, ProxyConfig,
    Url, filename,
};
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use tokio::sync::broadcast::error::RecvError;

use crate::relay;
use crate::store::{Item, Saved, Settings, Status};

/// Downloads that run at the same time.
const AT_ONCE: usize = 3;

/// How often a running download's progress is made safe against the app being ended.
const CHECKPOINT: Duration = Duration::from_secs(3);

struct State {
    saved: Saved,
    /// The running ones, by item. A paused one stays until the engine has let go of its file.
    runs: HashMap<String, DownloadHandle>,
    /// Between `run` and `hold`.
    allowed: bool,
}

struct Inner {
    engine: Engine,
    downloads: PathBuf,
    file: PathBuf,
    state: Mutex<State>,
}

/// The app's downloads.
pub struct Core {
    rt: Runtime,
    inner: Arc<Inner>,
}

fn engine_config(s: &Settings) -> EngineConfig {
    EngineConfig {
        // A phone: half of what the Windows app keeps in memory.
        memory_budget: 32 << 20,
        default_proxy: ProxyConfig::None,
        relay: s.relay(),
        ..EngineConfig::default()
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
        let engine = Engine::new(engine_config(&saved.settings));
        Ok(Self {
            rt,
            inner: Arc::new(Inner {
                engine,
                downloads,
                file,
                state: Mutex::new(State {
                    saved,
                    runs: HashMap::new(),
                    allowed: false,
                }),
            }),
        })
    }

    /// Answers one request of the Kotlin side: `{"do": "add", "url": "…"}`. The answer is an object, with
    /// `error` when it didn't work. `check` waits for the network, `hold` for the files: not for the main thread.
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
                let s = serde_json::from_value(v["settings"].clone()).map_err(|e| e.to_string())?;
                self.save_settings(s);
            }
            "check" => {
                let cfg = self.inner.engine.config();
                let c = self
                    .rt
                    .block_on(relay::check(&cfg, text("url"), text("key")));
                return serde_json::to_value(c).map_err(|e| e.to_string());
            }
            "add" => return Ok(json!({ "id": self.add(text("url"))? })),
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
    fn add(&self, url: &str) -> Result<String, String> {
        let url = Url::parse(url.trim()).map_err(|_| "notALink".to_string())?;
        if !matches!(url.scheme(), "http" | "https" | "ftp" | "ftps") || url.host_str().is_none() {
            return Err("notALink".into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let name = filename::name_from_url(&url)
            .or_else(|| url.host_str().map(str::to_owned))
            .unwrap_or_default();
        let mut st = self.inner.lock();
        st.saved.items.insert(
            0,
            Item {
                id: id.clone(),
                url: url.into(),
                name,
                status: Status::Waiting,
                downloaded: 0,
                total: None,
                path: None,
                error: None,
                relayed: false,
                colo: None,
                resume: None,
            },
        );
        self.inner.save(&st);
        self.inner.fill(&mut st);
        Ok(id)
    }

    fn save_settings(&self, s: Settings) {
        let mut st = self.inner.lock();
        self.inner.engine.update_config(engine_config(&s));
        st.saved.settings = s;
        self.inner.save(&st);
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
            self.inner.save(&st);
            st.runs.values().cloned().collect()
        };
        for r in &runs {
            r.request_pause();
        }
        self.rt.block_on(async {
            for _ in 0..100 {
                if self.inner.lock().runs.is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
    }

    /// The list as the app shows it, with the running ones' progress. No key in it.
    fn state(&self) -> Value {
        let st = self.inner.lock();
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
                    "speed": 0, "connections": 0, "secondsLeft": null,
                });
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
                }
                v
            })
            .collect();
        json!({
            "items": items,
            "speed": speed,
            "relayOn": st.saved.settings.relay().is_some(),
            "allowed": st.allowed,
        })
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn save(&self, st: &State) {
        if let Err(e) = st.saved.save(&self.file) {
            tracing::error!("the list can't be saved: {e}");
        }
    }

    fn run(self: &Arc<Self>) {
        let mut st = self.lock();
        st.allowed = true;
        self.fill(&mut st);
    }

    fn pause(&self, id: &str) {
        let mut st = self.lock();
        if let Some(i) = st.item(id)
            && matches!(i.status, Status::Waiting | Status::Running)
        {
            i.status = Status::Paused;
            if let Some(run) = st.runs.get(id) {
                run.request_pause();
            }
            self.save(&st);
        }
    }

    fn resume(self: &Arc<Self>, id: &str) {
        let mut st = self.lock();
        if let Some(i) = st.item(id)
            && matches!(i.status, Status::Paused | Status::Failed)
        {
            i.status = Status::Waiting;
            i.error = None;
            self.save(&st);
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
        if let Some(run) = st.runs.get(id) {
            run.cancel(true);
        } else if let Some(r) = &item.resume {
            let _ = std::fs::remove_file(&r.part_path);
        }
        if delete && let Some(path) = &item.path {
            let _ = std::fs::remove_file(path);
        }
        self.save(&st);
    }

    /// Starts waiting downloads, the oldest first, while there is room.
    fn fill(self: &Arc<Self>, st: &mut State) {
        while st.allowed && st.runs.len() < AT_ONCE {
            let State { saved, runs, .. } = &mut *st;
            let Some(item) = saved
                .items
                .iter_mut()
                .rev()
                .find(|i| i.status == Status::Waiting && !runs.contains_key(&i.id))
            else {
                return;
            };
            let Ok(url) = Url::parse(&item.url) else {
                item.status = Status::Failed;
                continue;
            };
            let host = url.host_str().unwrap_or_default().to_owned();
            let relay = saved.settings.relay();
            item.status = Status::Running;
            item.error = None;
            item.relayed = relay.as_ref().is_some_and(|r| !r.allows_direct(&url));
            tracing::info!(
                "connection: downloading from {host}{}",
                if item.relayed {
                    " through the relay"
                } else {
                    ""
                }
            );
            let req = DownloadRequest::new(url, self.downloads.clone());
            let handle = self.engine.start(req, item.resume.clone(), Vec::new());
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
                            self.save(&st);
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
        self.save(&st);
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
        self.save(&st);
    }
}

impl State {
    fn item(&mut self, id: &str) -> Option<&mut Item> {
        self.saved.items.iter_mut().find(|i| i.id == id)
    }
}

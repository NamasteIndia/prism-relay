//! Runs the V2Ray engine (Xray) while Settings › V2Ray is on: installs it the first time,
//! starts it again when it stops or the server changes, and measures the connection.
//!
//! It listens on a fixed port of this computer. While it isn't running, what should go through it
//! fails and is tried again; nothing falls back to a direct connection.

use super::{Core, jobs, relay};
use crate::browser_proxy::BrowserProxy;
use crate::settings::{Settings, V2rayServer};
use crate::v2ray::{self, ENGINE_VERSION};
use anyhow::{Context, Result, anyhow, ensure};
use futures_util::StreamExt;
use prism_engine::ProxyConfig;
use prism_video::process::{Spawned, command};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const RELEASES: &str = "https://github.com/XTLS/Xray-core/releases/download";
/// Answers with nothing, quickly; v2rayN measures with it too.
const PING: &str = "https://www.gstatic.com/generate_204";
const WHERE_AM_I: &str = "https://ipinfo.io/json";
/// How long the engine may take until it listens.
const START_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum V2rayState {
    #[default]
    Off,
    /// Switched on, but there is no server yet.
    NoServer,
    Installing,
    Starting,
    On,
    /// The engine runs, but nothing comes back through the server.
    NoAnswer,
    Error,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct V2rayStatus {
    pub state: V2rayState,
    pub error: Option<String>,
    /// Percent of the engine's download.
    pub progress: Option<u8>,
    pub ping_ms: Option<u32>,
    /// The address sites see, and its country.
    pub exit_ip: Option<String>,
    pub exit_country: Option<String>,
    pub version: String,
    /// The torrents still take the way from before the change.
    pub restart_for_torrents: bool,
}

pub struct Runner {
    status: parking_lot::Mutex<V2rayStatus>,
    browser: parking_lot::Mutex<BrowserProxy>,
    /// The settings changed, "Try again" was pressed, or the app closes.
    wake: tokio::sync::Notify,
    again: AtomicBool,
    closing: AtomicBool,
    /// Counts the engine's starts, so that a measurement knows whether it is still about this one.
    run: AtomicU64,
}

impl Runner {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            status: Default::default(),
            browser: parking_lot::Mutex::new(BrowserProxy::new(data_dir)),
            wake: Default::default(),
            again: Default::default(),
            closing: Default::default(),
            run: Default::default(),
        }
    }

    fn set(&self, state: V2rayState, error: Option<String>) {
        *self.status.lock() = V2rayStatus {
            state,
            error,
            ..Default::default()
        };
    }

    pub fn settings_changed(&self) {
        self.wake.notify_one();
    }
}

/// What the engine is started with.
#[derive(Clone, PartialEq)]
struct Wanted {
    config: String,
    port: u16,
    address: String,
    kind: &'static str,
}

fn wanted(s: &Settings) -> Result<Option<Wanted>, String> {
    let Some(server) = s.v2ray.chosen().filter(|_| s.v2ray.enabled) else {
        return Ok(None);
    };
    let server = v2ray::parse(&server.link)?;
    Ok(Some(Wanted {
        config: v2ray::config(&server, s.v2ray.port).to_string(),
        port: s.v2ray.port,
        address: server.address,
        kind: server.kind,
    }))
}

/// Why the engine isn't running.
struct Failure {
    why: String,
    /// Trying again by itself may help.
    retry: bool,
}

fn passing(e: impl std::fmt::Display) -> Failure {
    Failure {
        why: e.to_string(),
        retry: true,
    }
}

fn lasting(e: impl std::fmt::Display) -> Failure {
    Failure {
        why: e.to_string(),
        retry: false,
    }
}

impl Core {
    pub fn v2ray_status(&self) -> V2rayStatus {
        let taken = self.0.torrent_route.get().map(|r| *r == "v2ray");
        V2rayStatus {
            version: ENGINE_VERSION.into(),
            restart_for_torrents: taken
                .is_some_and(|t| t != self.settings().v2ray.carries_torrents()),
            ..self.0.v2ray.status.lock().clone()
        }
    }

    /// Adds the servers in pasted text and uses the first new one. Returns how many are new.
    pub fn v2ray_add(&self, text: &str) -> Result<usize> {
        let links = v2ray::links_in(text);
        ensure!(!links.is_empty(), "There is no server link in that text");
        let v = self.settings().v2ray;
        let mut servers = v.servers;
        let mut first = None;
        let (mut new, mut problem) = (0, None);
        for link in links {
            match v2ray::parse(&link) {
                Ok(s) => {
                    if servers.iter().any(|have| have.link == link) {
                        continue;
                    }
                    let id = uuid::Uuid::new_v4().to_string();
                    first.get_or_insert_with(|| id.clone());
                    servers.push(V2rayServer {
                        id,
                        name: s.name,
                        kind: s.kind.into(),
                        address: s.address,
                        link,
                    });
                    new += 1;
                }
                Err(e) => problem = Some(e),
            }
        }
        let Some(first) = first else {
            return match problem {
                Some(e) => Err(anyhow!(e)),
                None => Ok(0),
            };
        };
        self.update_settings(&serde_json::json!({"v2ray": {"servers": servers, "server": first}}))?;
        Ok(new)
    }

    /// Measures again, or starts the engine again if it failed.
    pub async fn v2ray_test(&self) -> V2rayStatus {
        let state = self.v2ray_status().state;
        match state {
            V2rayState::On | V2rayState::NoAnswer => {
                let run = self.0.v2ray.run.load(Ordering::SeqCst);
                self.measure_v2ray(self.settings().v2ray.port, run).await;
            }
            V2rayState::Error => {
                self.0.v2ray.again.store(true, Ordering::SeqCst);
                self.0.v2ray.wake.notify_one();
            }
            _ => {}
        }
        self.v2ray_status()
    }

    pub(super) fn spawn_v2ray(&self) {
        let core = self.clone();
        tokio::spawn(async move { core.run_v2ray().await });
    }

    /// Puts the browser's setting back and stops the engine, before the app closes.
    pub(super) async fn stop_v2ray(&self) {
        let r = &self.0.v2ray;
        r.closing.store(true, Ordering::SeqCst);
        r.browser.lock().off();
        r.wake.notify_one();
        for _ in 0..20 {
            if r.status.lock().state == V2rayState::Off {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    fn v2ray_wanted(&self) -> Result<Option<Wanted>, String> {
        if self.0.v2ray.closing.load(Ordering::SeqCst) {
            return Ok(None);
        }
        wanted(&self.settings())
    }

    async fn run_v2ray(&self) {
        let r = &self.0.v2ray;
        let mut failures = 0u32;
        loop {
            let now = self.v2ray_wanted();
            let failure = match &now {
                Ok(None) => {
                    let missing =
                        self.settings().v2ray.enabled && !r.closing.load(Ordering::SeqCst);
                    r.set(
                        if missing {
                            V2rayState::NoServer
                        } else {
                            V2rayState::Off
                        },
                        None,
                    );
                    None
                }
                Err(e) => Some(lasting(e)),
                Ok(Some(w)) => {
                    let began = Instant::now();
                    let end = tokio::select! {
                        _ = self.v2ray_changed(&now) => None,
                        f = self.run_engine(w) => Some(f),
                    };
                    let Some(f) = end else {
                        failures = 0;
                        continue;
                    };
                    if began.elapsed() > Duration::from_secs(60) {
                        failures = 0;
                    }
                    Some(f)
                }
            };
            let mut pause = None;
            if let Some(f) = failure {
                tracing::warn!("V2Ray: {}", f.why);
                r.set(V2rayState::Error, Some(f.why));
                if f.retry {
                    pause = Some(Duration::from_secs(3 << failures.min(5)));
                    failures += 1;
                }
            }
            self.sync_browser();
            match pause {
                Some(p) => {
                    tokio::select! {
                        _ = self.v2ray_changed(&now) => failures = 0,
                        _ = tokio::time::sleep(p) => {}
                    }
                }
                None => self.v2ray_changed(&now).await,
            }
        }
    }

    /// Returns once the engine must be started anew, or not at all.
    async fn v2ray_changed(&self, now: &Result<Option<Wanted>, String>) {
        loop {
            self.0.v2ray.wake.notified().await;
            if self.0.v2ray.again.swap(false, Ordering::SeqCst) || self.v2ray_wanted() != *now {
                return;
            }
            // On or off without a server looks the same to the engine.
            let enabled = self.settings().v2ray.enabled;
            {
                let mut st = self.0.v2ray.status.lock();
                if matches!(st.state, V2rayState::Off | V2rayState::NoServer) {
                    st.state = if enabled {
                        V2rayState::NoServer
                    } else {
                        V2rayState::Off
                    };
                }
            }
            self.sync_browser();
        }
    }

    /// The browser goes through the engine only while it runs.
    fn sync_browser(&self) {
        let v = self.settings().v2ray;
        let r = &self.0.v2ray;
        let runs = matches!(r.status.lock().state, V2rayState::On | V2rayState::NoAnswer);
        let mut browser = r.browser.lock();
        if runs && v.enabled && v.browser && !r.closing.load(Ordering::SeqCst) {
            if let Err(e) = browser.on(v.port, &v.direct) {
                tracing::warn!("the browser couldn't be sent through V2Ray: {e}");
            }
        } else {
            browser.off();
        }
    }

    /// Runs the engine until it stops by itself. Dropping this ends it.
    async fn run_engine(&self, w: &Wanted) -> Failure {
        match self.start_engine(w).await {
            Ok(mut running) => {
                let status = running.process.child.wait().await;
                let last = running.said.lock().clone();
                passing(format!(
                    "The engine stopped ({}){}",
                    status.map_or_else(|e| e.to_string(), |s| s.to_string()),
                    if last.is_empty() {
                        last
                    } else {
                        format!(": {last}")
                    }
                ))
            }
            Err(f) => f,
        }
    }

    async fn start_engine(&self, w: &Wanted) -> Result<Running, Failure> {
        let r = &self.0.v2ray;
        r.set(V2rayState::Starting, None);
        let exe = self
            .v2ray_engine()
            .await
            .map_err(|e| passing(format!("The engine couldn't be downloaded: {e:#}")))?;
        r.set(V2rayState::Starting, None);
        // The one before may need a moment to let go of the port.
        let mut free = false;
        for _ in 0..15 {
            free = TcpListener::bind(("127.0.0.1", w.port)).await.is_ok();
            if free {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        if !free {
            return Err(passing(format!(
                "Port {} is used by another program. Choose another local port.",
                w.port
            )));
        }
        let mut cmd = command(&exe);
        // Over its input, so that the server's ID isn't in another file or the task manager.
        cmd.args(["run", "-c", "stdin:"]).stdin(Stdio::piped());
        let mut process = Spawned::spawn(&mut cmd).map_err(|e| {
            lasting(format!(
                "The engine doesn't start: {e}. An antivirus may have blocked it."
            ))
        })?;
        let said = Said::default();
        if let Some(out) = process.child.stdout.take() {
            listen(out, said.clone());
        }
        if let Some(err) = process.child.stderr.take() {
            listen(err, said.clone());
        }
        if let Some(mut input) = process.child.stdin.take() {
            input
                .write_all(w.config.as_bytes())
                .await
                .map_err(passing)?;
        }
        let began = Instant::now();
        while TcpStream::connect(("127.0.0.1", w.port)).await.is_err() {
            if let Ok(Some(_)) = process.child.try_wait() {
                // Its last words may still be on their way.
                tokio::time::sleep(Duration::from_millis(100)).await;
                return Err(lasting(format!(
                    "The engine refused this server: {}",
                    said.lock()
                )));
            }
            if began.elapsed() > START_TIMEOUT {
                return Err(passing("The engine didn't start in time"));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        tracing::info!(
            "connection: V2Ray connected through a {} server at {}, listening on port {}",
            w.kind,
            w.address,
            w.port
        );
        r.set(V2rayState::On, None);
        self.sync_browser();
        let run = r.run.fetch_add(1, Ordering::SeqCst) + 1;
        let (core, port) = (self.clone(), w.port);
        tokio::spawn(async move { core.measure_v2ray(port, run).await });
        Ok(Running { process, said })
    }

    /// Whether data comes back through the server, how fast, and which address sites see.
    async fn measure_v2ray(&self, port: u16, run: u64) {
        let ping = ping(port).await;
        let exit = match &ping {
            Ok(_) => exit(port).await,
            Err(_) => None,
        };
        let r = &self.0.v2ray;
        let mut st = r.status.lock();
        let ours = matches!(st.state, V2rayState::On | V2rayState::NoAnswer);
        if !ours || r.run.load(Ordering::SeqCst) != run {
            return;
        }
        match ping {
            Ok(ms) => {
                tracing::info!("connection: V2Ray answered in {ms} ms");
                st.state = V2rayState::On;
                st.ping_ms = Some(ms);
                st.error = None;
                (st.exit_ip, st.exit_country) = exit.map_or((None, None), |(ip, c)| (Some(ip), c));
            }
            Err(e) => {
                tracing::info!("connection: no answer through V2Ray: {e:#}");
                st.state = V2rayState::NoAnswer;
                st.ping_ms = None;
                st.error = Some(format!("{e:#}"));
            }
        }
    }

    /// The engine's program, downloaded and checked if it isn't there yet.
    async fn v2ray_engine(&self) -> Result<PathBuf> {
        let tools = self.0.data_dir.join("tools");
        let dir = tools.join(format!("xray-{ENGINE_VERSION}"));
        let exe = dir.join(format!("xray{}", std::env::consts::EXE_SUFFIX));
        if exe.is_file() {
            return Ok(exe);
        }
        let asset = v2ray::engine_asset().context("not available for this computer")?;
        let r = &self.0.v2ray;
        r.set(V2rayState::Installing, None);
        let url = format!("{RELEASES}/v{ENGINE_VERSION}/{asset}");
        tracing::info!("connection: downloading the V2Ray engine from {url}");
        let client = own_client(&self.settings())?;
        let sums = client.get(format!("{url}.dgst")).send().await?;
        let sums = sums.error_for_status()?.text().await?;
        let expected =
            prism_video::tools::parse_single_checksum(&sums).context("its checksum is missing")?;
        let resp = client.get(&url).send().await?.error_for_status()?;
        let total = resp.content_length().unwrap_or(0);
        let mut data: Vec<u8> = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            data.extend_from_slice(&chunk?);
            if let Some(percent) = (data.len() as u64 * 100).checked_div(total) {
                r.status.lock().progress = Some(percent.min(100) as u8);
            }
        }
        tokio::task::spawn_blocking(move || {
            ensure!(
                prism_video::tools::sha256_hex(&data) == expected,
                "it doesn't match its checksum"
            );
            unpack(&data, &dir)?;
            forget_others(&tools, &dir);
            anyhow::Ok(())
        })
        .await??;
        Ok(exe)
    }
}

type Said = Arc<parking_lot::Mutex<String>>;

struct Running {
    process: Spawned,
    /// The last thing the engine wrote.
    said: Said,
}

/// Keeps the engine's output from filling up, and its last line.
fn listen(out: impl AsyncRead + Unpin + Send + 'static, said: Said) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(out).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            // It names the sites that are visited: only for the detailed log.
            tracing::debug!("xray: {line}");
            // "a > b > the reason"
            if let Some(why) = line.rsplit(" > ").next().filter(|l| !l.trim().is_empty()) {
                *said.lock() = why.trim().to_string();
            }
        }
    });
}

/// The program and its licence out of the release's archive.
fn unpack(archive: &[u8], dir: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive))?;
    std::fs::create_dir_all(dir)?;
    let program = format!("xray{}", std::env::consts::EXE_SUFFIX);
    // The program last: once it is there, the rest is too.
    for name in ["LICENSE", program.as_str()] {
        let part = dir.join(format!("{name}.part"));
        let mut file = std::fs::File::create(&part)?;
        std::io::copy(&mut zip.by_name(name).context(name.to_string())?, &mut file)?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::rename(&part, dir.join(name))?;
    }
    Ok(())
}

/// Engines of earlier app versions.
fn forget_others(tools: &Path, keep: &Path) {
    for entry in std::fs::read_dir(tools).into_iter().flatten().flatten() {
        let path = entry.path();
        if path != keep && path.is_dir() && entry.file_name().to_string_lossy().starts_with("xray-")
        {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

/// For the engine's download: the way downloads go without V2Ray.
fn own_client(s: &Settings) -> Result<reqwest::Client> {
    let b = reqwest::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .user_agent(format!("Prism/{}", crate::APP_VERSION));
    let b = match jobs::own_proxy(s) {
        ProxyConfig::None => b.no_proxy(),
        ProxyConfig::System => b,
        p => match jobs::url_of(p) {
            Some(url) => b.proxy(reqwest::Proxy::all(url)?),
            None => b,
        },
    };
    Ok(b.build()?)
}

fn through(port: u16) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("socks5h://127.0.0.1:{port}"))?)
        .timeout(Duration::from_secs(10))
        .user_agent(format!("Prism/{}", crate::APP_VERSION))
        .build()?)
}

async fn ping(port: u16) -> Result<u32> {
    tracing::info!("connection: asking www.gstatic.com through V2Ray whether it works");
    let client = through(port)?;
    let mut ms = 0;
    // The first answer also carries the time to connect.
    for _ in 0..2 {
        let began = Instant::now();
        client
            .get(PING)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    anyhow!("no answer in time")
                } else {
                    anyhow!("the server closed the connection")
                }
            })?
            .bytes()
            .await?;
        ms = u32::try_from(began.elapsed().as_millis()).unwrap_or(u32::MAX);
    }
    Ok(ms.max(1))
}

async fn exit(port: u16) -> Option<(String, Option<String>)> {
    tracing::info!("connection: asking ipinfo.io through V2Ray which address sites see");
    let r = through(port).ok()?.get(WHERE_AM_I).send().await.ok()?;
    relay::ipinfo_answer(&r.text().await.ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::CoreOptions;

    const ID: &str = "d342d11e-d424-4583-b36e-524ab1f0afa4";

    async fn core(dir: &Path) -> Core {
        Core::start(CoreOptions {
            data_dir: dir.to_path_buf(),
            ipc: false,
            clipboard: false,
        })
        .await
        .unwrap()
    }

    fn free_port() -> u16 {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.local_addr().unwrap().port()
    }

    async fn until(core: &Core, secs: u64, ok: impl Fn(&V2rayStatus) -> bool) -> V2rayStatus {
        let began = Instant::now();
        loop {
            let s = core.v2ray_status();
            if ok(&s) || began.elapsed() > Duration::from_secs(secs) {
                return s;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn servers_are_added_once_and_the_new_one_is_used() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let (a, b) = ("trojan://p@a.example:443#A", "trojan://p@b.example:443#B");
        assert_eq!(core.v2ray_add(a).unwrap(), 1);
        assert_eq!(
            core.v2ray_add(&format!("{a}\n{b}\nhttps://x.example"))
                .unwrap(),
            1
        );
        assert_eq!(core.v2ray_add(a).unwrap(), 0);
        assert!(core.v2ray_add("https://x.example").is_err());
        assert!(core.v2ray_add("hello").is_err());
        let v = core.settings().v2ray;
        assert_eq!(v.servers.len(), 2);
        assert_eq!(v.chosen().unwrap().name, "B");
        // Only added: nothing runs until it is switched on.
        assert_eq!(core.v2ray_status().state, V2rayState::Off);
        core.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn switched_on_without_a_server_it_waits_for_one() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        core.update_settings(&serde_json::json!({"v2ray": {"enabled": true}}))
            .unwrap();
        let s = until(&core, 5, |s| s.state == V2rayState::NoServer).await;
        assert_eq!(s.state, V2rayState::NoServer);
        core.shutdown().await;
    }

    /// Downloads the real engine and sends a file through a server of its own (ci.yml runs it).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "downloads the engine from GitHub"]
    async fn real_engine() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(&dir.path().join("data")).await;
        let (port, server_port) = (free_port(), free_port());
        core.update_settings(&serde_json::json!({"v2ray": {"enabled": true, "port": port}}))
            .unwrap();
        core.v2ray_add(&format!(
            "vless://{ID}@127.0.0.1:{server_port}?type=ws&security=none&path=%2F%3Fed%3D2048&encryption=none#test"
        ))
        .unwrap();
        let s = until(&core, 180, |s| {
            matches!(
                s.state,
                V2rayState::On | V2rayState::NoAnswer | V2rayState::Error
            )
        })
        .await;
        assert!(
            matches!(s.state, V2rayState::On | V2rayState::NoAnswer),
            "{s:?}"
        );

        // The other end: the same program as a server.
        let exe = core.v2ray_engine().await.unwrap();
        let config = serde_json::json!({
            "inbounds": [{
                "listen": "127.0.0.1", "port": server_port, "protocol": "vless",
                "settings": {"clients": [{"id": ID}], "decryption": "none"},
                "streamSettings": {"network": "ws", "wsSettings": {"path": "/"}},
            }],
            // Local addresses are refused otherwise.
            "outbounds": [{"protocol": "freedom", "settings": {"finalRules": [{"action": "allow"}]}}],
        });
        let mut cmd = command(&exe);
        cmd.args(["run", "-c", "stdin:"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut server = Spawned::spawn(&mut cmd).unwrap();
        let mut input = server.child.stdin.take().unwrap();
        input
            .write_all(config.to_string().as_bytes())
            .await
            .unwrap();
        drop(input);
        while TcpStream::connect(("127.0.0.1", server_port))
            .await
            .is_err()
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        let files = prism_testserver::TestServer::start(Default::default())
            .await
            .unwrap();
        let data: Vec<u8> = (0..5_000_000u32).map(|i| (i % 251) as u8).collect();
        files.put_blob("through.bin", data.clone(), "application/octet-stream");
        let got = through(port)
            .unwrap()
            .get(files.url("/blob/through.bin"))
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        assert!(got == data, "{} bytes", got.len());

        // Off: the engine is gone, and its port with it.
        core.update_settings(&serde_json::json!({"v2ray": {"enabled": false}}))
            .unwrap();
        let s = until(&core, 10, |s| s.state == V2rayState::Off).await;
        assert_eq!(s.state, V2rayState::Off);
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
        core.shutdown().await;
    }
}

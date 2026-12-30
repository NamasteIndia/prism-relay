//! Whole device (Settings › V2Ray and Settings › Proxy): the engine with a network adapter of its
//! own, which every program on this computer goes through.
//!
//! Only an administrator may add one, and Prism Relay doesn't run as one. So a second copy of it,
//! the helper, is started with Windows' permission prompt (`prism-relay.exe --v2ray-tunnel <pipe>`).
//! It runs the engine and nothing else, does what it is told over a pipe that only this app has,
//! and ends with the pipe: a crash of the app can't leave the computer in the tunnel. It stays
//! while the switch is on, so that choosing another server doesn't ask for permission again.
//!
//! With the kill switch it also sets [`super::killswitch`]'s filters, before the engine starts, and
//! keeps them while the engine is down. Only [`Order::Release`] ends them: when the pipe breaks without
//! it, the app crashed, and the helper goes on blocking until a new start of the app says otherwise
//! ([`release_held`]).
//!
//! The helper trusts nothing in the user's folders: the engine's files must match
//! [`v2ray::TUNNEL_FILES`] and run from a copy only administrators can change, and it makes the
//! configuration itself from the server's link.

use super::killswitch::Block;
use crate::v2ray::{self, OnCloudflare};
use anyhow::{Context, Result, anyhow, ensure};
use prism_video::process::{Spawned, command};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};
use tokio::sync::{Mutex, mpsc, watch};
use windows_sys::Win32::Foundation::{ERROR_CANCELLED, GetLastError};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    SHGetKnownFolderPath, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

/// The argument that makes the app the helper; the pipe's name follows it.
pub const FLAG: &str = "--v2ray-tunnel";
/// The helper's copies of the engine, in the programs folder.
const COPIES: &str = "Prism Relay Tunnel";
/// Exists for a moment when a helper that outlived its app may stop blocking.
const RELEASE: &str = r"\\.\pipe\prism-relay-kill-switch";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Start {
    /// Which start the news is about.
    pub run: u64,
    /// The folder of the downloaded engine.
    pub engine: PathBuf,
    /// The server's link, or a proxy's address.
    pub link: String,
    pub port: u16,
    pub direct: Vec<String>,
    /// The kill switch.
    pub block: bool,
    pub cloudflare: Option<OnCloudflare>,
    /// Where the engine says how much it carried.
    pub stats: u16,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Order {
    Start(Start),
    /// Ends the engine. The kill switch stays.
    Stop,
    /// Ends all, the kill switch too.
    Release,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum News {
    /// A line the engine wrote.
    Said(u64, String),
    /// It stopped, or didn't start.
    Ended(u64, String),
    /// Whether the kill switch is set.
    Blocking(bool),
}

pub(super) enum Refused {
    /// The permission prompt was answered with No.
    Declined,
    Other(anyhow::Error),
}

/// The app's end. The helper ends once every copy of this is gone.
#[derive(Clone)]
pub(super) struct Helper {
    pub orders: mpsc::UnboundedSender<Order>,
    pub news: Arc<Mutex<mpsc::UnboundedReceiver<News>>>,
    /// Closed once the helper has ended.
    gone: watch::Receiver<()>,
    /// Breaks the pipe like a crash of the app.
    #[cfg(test)]
    pub crash: tokio::task::AbortHandle,
}

/// Set while the kill switch is, and cleared with the pipe.
struct Blocking(Arc<AtomicBool>);

impl Drop for Blocking {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Helper {
    pub fn is_gone(&self) -> bool {
        self.orders.is_closed()
    }

    /// Ends the helper, and with it the tunnel and the kill switch.
    pub async fn release(mut self) {
        let _ = self.orders.send(Order::Release);
        let _ = tokio::time::timeout(Duration::from_secs(5), self.gone.changed()).await;
    }

    /// Shows Windows' permission prompt and waits for the helper. `blocking` says from then on
    /// whether the kill switch is set.
    pub async fn launch(blocking: Arc<AtomicBool>) -> Result<Helper, Refused> {
        let name = format!(r"\\.\pipe\prism-relay-tunnel-{}", uuid::Uuid::new_v4());
        let mut pipe = ServerOptions::new()
            .first_pipe_instance(true)
            .max_instances(1)
            .create(&name)
            .map_err(|e| Refused::Other(e.into()))?;
        let arguments = helper_arguments(&name);
        tokio::task::spawn_blocking(move || run_as_administrator(&arguments))
            .await
            .map_err(|e| Refused::Other(e.into()))??;
        tokio::time::timeout(Duration::from_secs(20), pipe.connect())
            .await
            .map_err(|_| Refused::Other(anyhow!("the tunnel's helper didn't start")))?
            .map_err(|e| Refused::Other(e.into()))?;
        let (orders, mut todo) = mpsc::unbounded_channel::<Order>();
        let (tell, news) = mpsc::unbounded_channel();
        let (alive, gone) = watch::channel(());
        let blocking = Blocking(blocking);
        let _task = tokio::spawn(async move {
            let _alive = alive;
            let (read, mut write) = tokio::io::split(&mut pipe);
            let mut lines = BufReader::new(read).lines();
            let mut wanted = true;
            loop {
                tokio::select! {
                    order = todo.recv(), if wanted => {
                        // Nobody needs it any more: not a crash.
                        let order = order.unwrap_or(Order::Release);
                        wanted = !matches!(order, Order::Release);
                        if send(&mut write, &order).await.is_err() {
                            break;
                        }
                    }
                    line = lines.next_line() => {
                        let Ok(Some(line)) = line else { break };
                        match serde_json::from_str(&line) {
                            Ok(News::Blocking(on)) => blocking.0.store(on, Ordering::SeqCst),
                            Ok(n) => {
                                let _ = tell.send(n);
                            }
                            Err(_) => {}
                        }
                    }
                }
            }
        });
        Ok(Helper {
            orders,
            news: Arc::new(Mutex::new(news)),
            gone,
            #[cfg(test)]
            crash: _task.abort_handle(),
        })
    }
}

async fn send(to: &mut (impl AsyncWriteExt + Unpin), what: &impl Serialize) -> Result<()> {
    let mut line = serde_json::to_vec(what)?;
    line.push(b'\n');
    to.write_all(&line).await?;
    to.flush().await?;
    Ok(())
}

#[cfg(not(test))]
fn helper_arguments(pipe: &str) -> String {
    format!("{FLAG} {pipe}")
}

/// The test program is its own helper too.
#[cfg(test)]
fn helper_arguments(pipe: &str) -> String {
    format!("manager::tunnel::tests::helper --exact --ignored {pipe}")
}

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain([0]).collect()
}

fn run_as_administrator(arguments: &str) -> Result<(), Refused> {
    let exe = std::env::current_exe().map_err(|e| Refused::Other(e.into()))?;
    let (verb, file, parameters) = (wide("runas"), wide(exe), wide(arguments));
    // SAFETY: plain Win32 calls; the strings end in 0 and outlive the call.
    unsafe {
        let com = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = parameters.as_ptr();
        info.nShow = SW_HIDE;
        let error = (ShellExecuteExW(&mut info) == 0).then(|| GetLastError());
        if com {
            CoUninitialize();
        }
        match error {
            None => Ok(()),
            Some(ERROR_CANCELLED) => Err(Refused::Declined),
            Some(e) => Err(Refused::Other(
                std::io::Error::from_raw_os_error(e as i32).into(),
            )),
        }
    }
}

/// The helper's whole life. `pipe` is what the app passed after [`FLAG`].
pub fn serve(pipe: &str) -> Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(work(pipe))
}

type Slot = Arc<parking_lot::Mutex<Option<Block>>>;

/// Lets a helper that outlived a crashed app stop blocking, if there is one.
pub(super) async fn release_held() {
    if let Ok(pipe) = ServerOptions::new().create(RELEASE) {
        let _ = tokio::time::timeout(Duration::from_millis(1500), pipe.connect()).await;
    }
}

/// Goes on until [`release_held`], in a new start of the app or in its helper.
async fn hold() {
    while ClientOptions::new().open(RELEASE).is_err() {
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

async fn work(pipe: &str) -> Result<()> {
    let (read, mut write) = tokio::io::split(ClientOptions::new().open(pipe)?);
    let mut orders = BufReader::new(read).lines();
    let (tell, mut news) = mpsc::unbounded_channel();
    let mut engine: Option<tokio::task::JoinHandle<()>> = None;
    let block = Slot::default();
    let mut released = false;
    loop {
        tokio::select! {
            line = orders.next_line() => {
                let Ok(Some(line)) = line else { break };
                end(&mut engine).await;
                match serde_json::from_str(&line)? {
                    Order::Start(start) => {
                        let (tell, block) = (tell.clone(), block.clone());
                        engine = Some(tokio::spawn(async move {
                            let run = start.run;
                            let why = match run_engine(start, &tell, &block).await {
                                Ok(status) => status,
                                Err(e) => format!("{e:#}"),
                            };
                            let _ = tell.send(News::Ended(run, why));
                        }));
                    }
                    Order::Stop => {}
                    Order::Release => {
                        released = true;
                        break;
                    }
                }
            }
            Some(n) = news.recv() => {
                if send(&mut write, &n).await.is_err() {
                    break;
                }
            }
        }
    }
    end(&mut engine).await;
    let blocks = block.lock().is_some();
    if blocks && !released {
        hold().await;
    }
    block.lock().take();
    // Its files can go once Windows has let go of them.
    if let Ok(copies) = copies() {
        for _ in 0..20 {
            if !copies.exists() || std::fs::remove_dir_all(&copies).is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    Ok(())
}

/// Dropping the task ends the engine, and Windows takes its adapter, routes and filters with it.
async fn end(engine: &mut Option<tokio::task::JoinHandle<()>>) {
    if let Some(task) = engine.take() {
        task.abort();
        let _ = task.await;
    }
}

async fn run_engine(s: Start, tell: &mpsc::UnboundedSender<News>, block: &Slot) -> Result<String> {
    let server = v2ray::parse_any(&s.link).map_err(|e| anyhow!(e))?;
    // Prism Relay's own connections follow its own switches, and so do its video tools.
    let mut own = Vec::new();
    if let Some(name) = std::env::current_exe()?.file_name() {
        own.push(name.to_string_lossy().into_owned());
    }
    if let Some(tools) = s.engine.parent() {
        // Windows reports a program's path as it was started, or without short names.
        own.push(format!("{}/", tools.to_string_lossy().replace('\\', "/")));
        let tools = std::fs::canonicalize(tools)?;
        let tools = tools.to_string_lossy();
        let tools = tools.trim_start_matches(r"\\?\").replace('\\', "/");
        own.push(format!("{tools}/"));
    }
    let config = v2ray::tunnel_config(&server, s.port, &s.direct, &own, s.cloudflare, s.stats);
    let config = config.to_string();
    let engine = s.engine.clone();
    let exe = tokio::task::spawn_blocking(move || protected_copy(&engine)).await??;
    if s.block {
        // The one before allowed another copy of the engine. It goes once the new one is there.
        let new = Block::new(&[&std::env::current_exe()?, &exe])
            .context("the kill switch couldn't be set")?;
        let before = block.lock().replace(new);
        if before.is_none() {
            release_held().await;
        }
    } else {
        block.lock().take();
    }
    let _ = tell.send(News::Blocking(s.block));
    let mut cmd = command(&exe);
    cmd.args(["run", "-c", "stdin:"]).stdin(Stdio::piped());
    let mut process = Spawned::spawn(&mut cmd)?;
    let out = process.child.stdout.take().map(|o| pass_on(o, s.run, tell));
    let err = process.child.stderr.take().map(|o| pass_on(o, s.run, tell));
    if let Some(mut input) = process.child.stdin.take() {
        input.write_all(config.as_bytes()).await?;
    }
    let status = process.child.wait().await?;
    // Its last words come before the news of its end.
    for task in [out, err].into_iter().flatten() {
        let _ = tokio::time::timeout(Duration::from_secs(1), task).await;
    }
    Ok(status.to_string())
}

fn pass_on(
    out: impl AsyncRead + Unpin + Send + 'static,
    run: u64,
    tell: &mpsc::UnboundedSender<News>,
) -> tokio::task::JoinHandle<()> {
    let tell = tell.clone();
    tokio::spawn(async move {
        let mut lines = BufReader::new(out).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let _ = tell.send(News::Said(run, line));
        }
    })
}

/// Checks the engine's files and puts them where only administrators can change them.
fn protected_copy(engine: &Path) -> Result<PathBuf> {
    let to = copies()?.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&to)?;
    for (name, sum) in v2ray::TUNNEL_FILES {
        let data = std::fs::read(engine.join(name)).with_context(|| (*name).to_string())?;
        let is = prism_video::tools::sha256_hex(&data);
        ensure!(is == *sum, "{name} was changed since its release ({is})");
        std::fs::write(to.join(name), data)?;
    }
    Ok(to.join("xray.exe"))
}

fn copies() -> Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut path = std::ptr::null_mut();
    // SAFETY: Windows allocates the string, which ends in 0 and is freed here.
    unsafe {
        let r = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, std::ptr::null_mut(), &mut path);
        let found = (r >= 0 && !path.is_null()).then(|| {
            let len = (0..).take_while(|&i| *path.add(i) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, len))
        });
        CoTaskMemFree(path.cast());
        Ok(PathBuf::from(found.context("no programs folder")?).join(COPIES))
    }
}

#[cfg(test)]
mod tests {
    /// Not a test: what [`super::Helper::launch`] starts in one.
    #[test]
    #[ignore = "started by real_tunnel"]
    fn helper() {
        if let Some(pipe) = std::env::args().find(|a| a.starts_with(r"\\.\pipe\")) {
            super::serve(&pipe).unwrap();
        }
    }
}

//! Settings › V2Ray › Whole device: the engine with a network adapter of its own, which every
//! program on this computer goes through.
//!
//! Only an administrator may add one, and Prism Relay doesn't run as one. So a second copy of it,
//! the helper, is started with Windows' permission prompt (`prism-relay.exe --v2ray-tunnel <pipe>`).
//! It runs the engine and nothing else, does what it is told over a pipe that only this app has,
//! and ends with the pipe: a crash of the app can't leave the computer in the tunnel. It stays
//! while the switch is on, so that choosing another server doesn't ask for permission again.
//!
//! The helper trusts nothing in the user's folders: the engine's files must match
//! [`v2ray::TUNNEL_FILES`] and run from a copy only administrators can change, and it makes the
//! configuration itself from the server's link.

use crate::v2ray;
use anyhow::{Context, Result, anyhow, ensure};
use prism_video::process::{Spawned, command};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};
use tokio::sync::{Mutex, mpsc};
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Start {
    /// Which start the news is about.
    pub run: u64,
    /// The folder of the downloaded engine.
    pub engine: PathBuf,
    pub link: String,
    pub port: u16,
    pub direct: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Order {
    Start(Start),
    Stop,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum News {
    /// A line the engine wrote.
    Said(u64, String),
    /// It stopped, or didn't start.
    Ended(u64, String),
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
}

impl Helper {
    pub fn is_gone(&self) -> bool {
        self.orders.is_closed()
    }

    /// Shows Windows' permission prompt and waits for the helper.
    pub async fn launch() -> Result<Helper, Refused> {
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
        tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(&mut pipe);
            let mut lines = BufReader::new(read).lines();
            loop {
                tokio::select! {
                    order = todo.recv() => {
                        let Some(order) = order else { break };
                        if send(&mut write, &order).await.is_err() {
                            break;
                        }
                    }
                    line = lines.next_line() => {
                        let Ok(Some(line)) = line else { break };
                        if let Ok(n) = serde_json::from_str(&line) {
                            let _ = tell.send(n);
                        }
                    }
                }
            }
        });
        Ok(Helper {
            orders,
            news: Arc::new(Mutex::new(news)),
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

async fn work(pipe: &str) -> Result<()> {
    let (read, mut write) = tokio::io::split(ClientOptions::new().open(pipe)?);
    let mut orders = BufReader::new(read).lines();
    let (tell, mut news) = mpsc::unbounded_channel();
    let mut engine: Option<tokio::task::JoinHandle<()>> = None;
    loop {
        tokio::select! {
            line = orders.next_line() => {
                let Ok(Some(line)) = line else { break };
                end(&mut engine).await;
                if let Order::Start(start) = serde_json::from_str(&line)? {
                    let tell = tell.clone();
                    engine = Some(tokio::spawn(async move {
                        let run = start.run;
                        let why = match run_engine(start, &tell).await {
                            Ok(status) => status,
                            Err(e) => format!("{e:#}"),
                        };
                        let _ = tell.send(News::Ended(run, why));
                    }));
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

async fn run_engine(s: Start, tell: &mpsc::UnboundedSender<News>) -> Result<String> {
    let server = v2ray::parse(&s.link).map_err(|e| anyhow!(e))?;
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
    let config = v2ray::tunnel_config(&server, s.port, &s.direct, &own).to_string();
    let engine = s.engine.clone();
    let exe = tokio::task::spawn_blocking(move || protected_copy(&engine)).await??;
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

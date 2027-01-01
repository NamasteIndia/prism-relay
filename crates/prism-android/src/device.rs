//! The whole phone through a V2Ray server: runs the engine, Xray, as a program of its own. The Kotlin side opens the
//! tunnel (Android's `VpnService`) and hands it over as a file descriptor.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::runtime::Runtime;

use crate::v2ray;

/// Answers with nothing, as fast as it can.
const PING: &str = "https://www.gstatic.com/generate_204";

/// Starts of the engine that may fail in a row before the connection counts as failed.
const TRIES: u32 = 3;

#[derive(Default)]
struct Now {
    /// Counts the connections, so that an old one's thread doesn't touch the next.
    run: u64,
    state: &'static str,
    since: Option<Instant>,
    ping: Option<u64>,
    error: Option<String>,
    /// The engine's process.
    pid: Option<u32>,
}

/// The connection of the whole phone.
#[derive(Default)]
pub(crate) struct Device {
    now: Arc<Mutex<Now>>,
}

fn lock(now: &Mutex<Now>) -> MutexGuard<'_, Now> {
    now.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The Windows app's configuration, with the tunnel Android opened. `ips` is where the server's host was found: the
/// engine can't look up names itself before it is connected.
fn config(server: &v2ray::Server, port: u16, stats: u16, host: &str, ips: &[String]) -> Value {
    let mut c = v2ray::tunnel_config(server, port, &[], &[], None, stats);
    c["inbounds"][0]["settings"] = json!({ "name": "tun0", "mtu": 1500 });
    if !ips.is_empty() && server.kind != "wireguard" {
        c["dns"]["hosts"] = json!({ host: ips });
        for out in c["outbounds"].as_array_mut().into_iter().flatten() {
            if out["settings"]["address"] == host {
                out["streamSettings"]["sockopt"]["domainStrategy"] = json!("UseIP");
            }
        }
    }
    c
}

impl Device {
    /// For the app's screen and the notification.
    pub(crate) fn state(&self) -> Value {
        let n = lock(&self.now);
        json!({
            "state": if n.state.is_empty() { "off" } else { n.state },
            "seconds": n.since.map(|s| s.elapsed().as_secs()),
            "pingMs": n.ping,
            "error": n.error,
        })
    }

    pub(crate) fn stop(&self) {
        let mut n = lock(&self.now);
        let run = n.run + 1;
        kill(n.pid);
        *n = Now {
            run,
            ..Now::default()
        };
    }

    /// Starts the engine at `exe` for the tunnel `fd`, which stays the caller's. Returns the engine's port.
    pub(crate) fn start(
        &self,
        rt: &Runtime,
        exe: PathBuf,
        link: String,
        fd: i32,
    ) -> Result<u16, String> {
        v2ray::parse(&link)?;
        let (port, stats) = (free_port()?, free_port()?);
        self.stop();
        let run = {
            let mut n = lock(&self.now);
            n.state = "connecting";
            n.run
        };
        let now = self.now.clone();
        // A duplicate of its own, so that the engine can start again after the caller closed his.
        let tunnel = Tunnel::of(fd)?;
        // The engine ends with the thread that started it, and so with the app.
        std::thread::Builder::new()
            .name("v2ray".into())
            .spawn(move || keep_running(&now, run, &exe, &link, &tunnel, port, stats))
            .map_err(|e| e.to_string())?;
        let now = self.now.clone();
        rt.spawn(async move { watch(&now, run, port).await });
        Ok(port)
    }
}

fn free_port() -> Result<u16, String> {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| e.to_string())
}

/// Looks up the server and runs the engine until the connection ends, again when it stops by itself.
fn keep_running(
    now: &Mutex<Now>,
    run: u64,
    exe: &std::path::Path,
    link: &str,
    tunnel: &Tunnel,
    port: u16,
    stats: u16,
) {
    let mut failed = 0;
    while lock(now).run == run {
        let began = Instant::now();
        let why = one_run(now, run, exe, link, tunnel, port, stats)
            .err()
            .unwrap_or_else(|| "the engine stopped".into());
        if began.elapsed() > Duration::from_secs(60) {
            failed = 0;
        }
        failed += 1;
        {
            let mut n = lock(now);
            if n.run != run {
                return;
            }
            tracing::warn!("the V2Ray engine stopped: {why}");
            n.pid = None;
            n.since = None;
            n.ping = None;
            n.state = if failed < TRIES {
                "connecting"
            } else {
                "failed"
            };
            n.error = Some(why);
        }
        // In small steps, so that the tunnel isn't held open after the connection ended.
        for _ in 0..failed.min(10) * 8 {
            if lock(now).run != run {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

fn one_run(
    now: &Mutex<Now>,
    run: u64,
    exe: &std::path::Path,
    link: &str,
    tunnel: &Tunnel,
    port: u16,
    stats: u16,
) -> Result<(), String> {
    let mut server = v2ray::parse(link)?;
    let host = server
        .address
        .rsplit_once(':')
        .map_or(server.address.as_str(), |(h, _)| h)
        .trim_matches(['[', ']'])
        .to_owned();
    let mut ips = Vec::new();
    if host.parse::<std::net::IpAddr>().is_err() {
        tracing::info!("connection: looking up the V2Ray server");
        let found = std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), 443))
            .map_err(|_| "the server's address can't be found".to_string())?;
        // IPv4 first: many networks have no IPv6.
        let mut all: Vec<_> = found.map(|a| a.ip()).collect();
        all.sort_by_key(|ip| !ip.is_ipv4());
        if server.kind == "wireguard"
            && let Some(at) = all.first().and_then(|ip| v2ray::wireguard_at(link, *ip))
        {
            server = v2ray::parse(&at)?;
        }
        ips = all.iter().map(ToString::to_string).collect();
    }
    let config = config(&server, port, stats, &host, &ips).to_string();
    tracing::info!("connection: starting the V2Ray engine for the whole phone");
    spawn(now, run, exe, &config, tunnel)
}

/// Asks through the engine whether the server works, often until it does, then now and then.
async fn watch(now: &Mutex<Now>, run: u64, port: u16) {
    let cfg = prism_engine::EngineConfig {
        default_proxy: prism_engine::ProxyConfig::Socks5 {
            url: format!("socks5://127.0.0.1:{port}"),
            username: None,
            password: None,
        },
        ..Default::default()
    };
    let url = prism_engine::Url::parse(PING).expect("a valid address");
    let req = prism_engine::DownloadRequest::new(url, "");
    let mut silent = 0;
    tokio::time::sleep(Duration::from_millis(700)).await;
    while lock(now).run == run {
        tracing::info!("connection: asking www.gstatic.com through the engine whether it works");
        let began = Instant::now();
        let answer = tokio::time::timeout(
            Duration::from_secs(10),
            prism_engine::fetch_small(&cfg, &req, 1024),
        )
        .await;
        let ok = matches!(answer, Ok(Ok(_)));
        let wait = {
            let mut n = lock(now);
            if n.run != run {
                return;
            }
            if ok {
                silent = 0;
                n.state = "on";
                n.error = None;
                n.since.get_or_insert_with(Instant::now);
                n.ping = u64::try_from(began.elapsed().as_millis()).ok();
                60
            } else {
                silent += 1;
                if silent >= TRIES && n.pid.is_some() {
                    n.state = "failed";
                    n.since = None;
                    n.ping = None;
                    n.error = Some("the server doesn't answer".into());
                }
                2
            }
        };
        // In small steps, so that an ended connection isn't asked about.
        for _ in 0..wait {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if lock(now).run != run {
                return;
            }
        }
    }
}

#[cfg(unix)]
mod process {
    use std::io::{BufRead, BufReader, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::sync::Mutex;

    use super::{Now, lock};

    /// A duplicate of Android's tunnel.
    pub(super) struct Tunnel(OwnedFd);

    impl Tunnel {
        pub(super) fn of(fd: i32) -> Result<Self, String> {
            // SAFETY: only asks for a duplicate; an invalid descriptor is refused.
            let new = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 64) };
            if new < 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            // SAFETY: just made, and nobody else has it.
            Ok(Self(unsafe { OwnedFd::from_raw_fd(new) }))
        }
    }

    pub(super) fn kill(pid: Option<u32>) {
        if let Some(pid) = pid.and_then(|p| i32::try_from(p).ok()) {
            // SAFETY: our own child, which hasn't been waited for while `pid` is set.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }

    /// Runs the engine and waits for its end. The error is the last thing it said.
    pub(super) fn spawn(
        now: &Mutex<Now>,
        run: u64,
        exe: &Path,
        config: &str,
        tunnel: &Tunnel,
    ) -> Result<(), String> {
        let fd = tunnel.0.as_raw_fd();
        let mut cmd = Command::new(exe);
        cmd.args(["run", "-c", "stdin:"])
            .env("XRAY_TUN_FD", fd.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // SAFETY: both calls are allowed between fork and exec.
        unsafe {
            cmd.pre_exec(move || {
                #[cfg(any(target_os = "linux", target_os = "android"))]
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                // Only this program gets the tunnel.
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("the engine doesn't start: {e}"))?;
        {
            let mut n = lock(now);
            if n.run != run {
                drop(n);
                let _ = child.kill();
                let _ = child.wait();
                return Ok(());
            }
            n.pid = Some(child.id());
        }
        // Over its input, so that the server's password isn't in a file.
        if let Some(mut input) = child.stdin.take() {
            let _ = input.write_all(config.as_bytes());
        }
        let mut said = String::new();
        for line in BufReader::new(child.stdout.take().expect("piped"))
            .lines()
            .map_while(Result::ok)
        {
            // It names the sites that are visited: only for the detailed log.
            tracing::debug!("xray: {line}");
            if let Some(why) = line.rsplit(" > ").next().filter(|l| !l.trim().is_empty()) {
                said = why.trim().to_owned();
            }
        }
        // Before the process is waited for: its number may belong to another afterwards.
        {
            let mut n = lock(now);
            if n.run == run {
                n.pid = None;
            }
        }
        let _ = child.wait();
        if said.is_empty() { Ok(()) } else { Err(said) }
    }
}

#[cfg(not(unix))]
mod process {
    //! Only so that the tests build on Windows.
    use std::path::Path;
    use std::sync::Mutex;

    use super::Now;

    pub(super) struct Tunnel;

    impl Tunnel {
        pub(super) fn of(_: i32) -> Result<Self, String> {
            Err("only on Android".into())
        }
    }

    pub(super) fn kill(_: Option<u32>) {}

    pub(super) fn spawn(
        _: &Mutex<Now>,
        _: u64,
        _: &Path,
        _: &str,
        _: &Tunnel,
    ) -> Result<(), String> {
        Err("only on Android".into())
    }
}

use process::{Tunnel, kill, spawn};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_gets_androids_tunnel_and_the_servers_address() {
        let s = v2ray::parse("trojan://p@vpn.example:443#Home").unwrap();
        let c = config(&s, 1000, 1001, "vpn.example", &["203.0.113.5".into()]);
        assert_eq!(c["inbounds"][0]["protocol"], "tun");
        // Routes and addresses are Android's business.
        assert_eq!(
            c["inbounds"][0]["settings"],
            json!({ "name": "tun0", "mtu": 1500 })
        );
        assert_eq!(c["dns"]["hosts"], json!({ "vpn.example": ["203.0.113.5"] }));
        for n in [0, 1] {
            let out = &c["outbounds"][n];
            assert_eq!(out["settings"]["address"], "vpn.example");
            assert_eq!(out["streamSettings"]["sockopt"]["domainStrategy"], "UseIP");
        }
        let c = config(&s, 1000, 1001, "vpn.example", &[]);
        assert!(c["dns"]["hosts"].is_null());
    }

    #[test]
    fn an_unreadable_link_starts_nothing() {
        let rt = Runtime::new().unwrap();
        let d = Device::default();
        assert!(d.start(&rt, "xray".into(), "ss://x".into(), 0).is_err());
        assert_eq!(d.state()["state"], "off");
    }
}

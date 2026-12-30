//! Beta: TCP connections (torrent peers, HTTP trackers) through the Cloudflare Worker relay.
//!
//! [`start_tcp_tunnel`] listens on a local SOCKS5 port. Each `CONNECT` opens a WebSocket to
//! `<relay>/tcp?host=<host>&port=<port>` with the key in the `x-proxy-key` header. The Worker
//! opens the TCP connection (`connect()` from `cloudflare:sockets`), sends the text `ok` once
//! it is open (or closes the WebSocket if it can't), and from then on both sides pass the bytes
//! as binary messages. A Worker can't take incoming connections or send UDP, so only outgoing
//! TCP goes this way.
//!
//! [`TcpTunnel::switch`] moves it to another relay (another region) while it runs: connections
//! through the one before are closed, so that no peer goes on seeing the old address.

use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use url::Url;

use crate::error::EngineError;
use crate::http::client::base_tls_config;
use crate::request::RelayConfig;
use crate::traffic::{Carried, moved};

/// How long the Worker may take to open a connection.
const OPEN_TIMEOUT: Duration = Duration::from_secs(20);

/// Bytes read from a local connection per WebSocket message.
const CHUNK: usize = 32 * 1024;

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

type Ws = WebSocketStream<Box<dyn Io>>;

/// Where and how to reach the Worker.
struct Relay {
    /// `ws(s)://…/tcp`.
    url: Url,
    host: String,
    port: u16,
    tls: Option<(
        tokio_rustls::TlsConnector,
        rustls::pki_types::ServerName<'static>,
    )>,
    key: Option<String>,
    /// Where `host` is, when it was looked up before; empty = by its name.
    addrs: Vec<SocketAddr>,
}

/// Why the Worker doesn't open a connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelRefusal {
    /// Its `TCP_TUNNEL` isn't "on".
    Off,
    /// It has another key.
    Key,
    /// It answered, but couldn't connect to the address asked for.
    Unreachable,
    /// Anything else, in words. Trying again may help.
    Other(String),
}

impl std::fmt::Display for TunnelRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Off => "the Worker's TCP tunnel is off (TCP_TUNNEL)",
            Self::Key => "the Worker refused the key",
            Self::Unreachable => "the relay couldn't connect there",
            Self::Other(why) => why,
        })
    }
}

impl From<String> for TunnelRefusal {
    fn from(why: String) -> Self {
        Self::Other(why)
    }
}

/// What the Worker answered instead of opening the WebSocket.
fn refusal(e: tokio_tungstenite::tungstenite::Error) -> TunnelRefusal {
    if let tokio_tungstenite::tungstenite::Error::Http(answer) = &e {
        let why = answer.headers().get("x-relay-error");
        match why.and_then(|v| v.to_str().ok()) {
            Some("tunnel-off") => return TunnelRefusal::Off,
            Some("key") => return TunnelRefusal::Key,
            _ => {}
        }
        if answer.status().as_u16() == 429 {
            return TunnelRefusal::Other("the Worker's daily limit is used up".into());
        }
    }
    TunnelRefusal::Other(format!("WebSocket to the relay: {e}"))
}

impl Relay {
    fn new(cfg: &RelayConfig) -> Result<Self, EngineError> {
        let invalid = |m: String| EngineError::InvalidUrl {
            message: format!("relay: {m}"),
        };
        let base = Url::parse(cfg.url.trim()).map_err(|e| invalid(e.to_string()))?;
        let secure = match base.scheme() {
            "https" => true,
            "http" => false,
            _ => return Err(invalid("an http(s) address is needed".into())),
        };
        let host = base
            .host_str()
            .ok_or_else(|| invalid("the address has no host".into()))?
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        let port = base.port_or_known_default().unwrap_or(443);
        let mut url = base.join("tcp").map_err(|e| invalid(e.to_string()))?;
        // A key given in the address itself (`?key=`) goes along.
        url.set_query(base.query());
        url.set_fragment(None);
        url.set_scheme(if secure { "wss" } else { "ws" })
            .map_err(|()| invalid("can't make a WebSocket address".into()))?;
        let tls = if secure {
            let mut cfg = base_tls_config().map_err(|e| EngineError::Network {
                message: format!("TLS setup failed: {e}"),
            })?;
            // The WebSocket handshake is HTTP/1.1.
            cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
            let name = rustls::pki_types::ServerName::try_from(host.clone())
                .map_err(|e| invalid(e.to_string()))?;
            Some((tokio_rustls::TlsConnector::from(Arc::new(cfg)), name))
        } else {
            None
        };
        let key = Some(cfg.key.trim().to_string()).filter(|k| !k.is_empty());
        if let Some(k) = &key {
            HeaderValue::from_str(k).map_err(|e| invalid(e.to_string()))?;
        }
        Ok(Self {
            url,
            host,
            port,
            tls,
            key,
            addrs: Vec::new(),
        })
    }

    /// A WebSocket the Worker has connected to `host:port`.
    async fn open(&self, host: &str, port: u16) -> Result<Ws, TunnelRefusal> {
        let mut url = self.url.clone();
        url.query_pairs_mut()
            .append_pair("host", host)
            .append_pair("port", &port.to_string());
        let tcp = if self.addrs.is_empty() {
            TcpStream::connect((self.host.as_str(), self.port)).await
        } else {
            TcpStream::connect(&self.addrs[..]).await
        }
        .map_err(|e| format!("connect to the relay: {e}"))?;
        let _ = tcp.set_nodelay(true);
        let io: Box<dyn Io> = match &self.tls {
            Some((connector, name)) => Box::new(
                connector
                    .connect(name.clone(), tcp)
                    .await
                    .map_err(|e| format!("TLS with the relay: {e}"))?,
            ),
            None => Box::new(tcp),
        };
        let mut req = url
            .as_str()
            .into_client_request()
            .map_err(|e| e.to_string())?;
        if let Some(k) = &self.key {
            let mut v = HeaderValue::from_str(k).map_err(|e| e.to_string())?;
            v.set_sensitive(true);
            req.headers_mut().insert(crate::http::relay::KEY_HEADER, v);
        }
        let (mut ws, _) = tokio_tungstenite::client_async(req, io)
            .await
            .map_err(refusal)?;
        match tokio::time::timeout(OPEN_TIMEOUT, ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) if t.as_str() == "ok" => {
                crate::heard::heard_from(&self.host);
                Ok(ws)
            }
            Ok(Some(Ok(Message::Close(_)))) => return Err(TunnelRefusal::Unreachable),
            Ok(Some(Err(e))) => Err(e.to_string()),
            Ok(_) => Err("the relay closed the connection".to_string()),
            Err(_) => Err("the relay didn't connect in time".to_string()),
        }
        .map_err(TunnelRefusal::Other)
    }
}

/// How long an address that isn't on Cloudflare, or didn't say, is not asked again.
const ASK_AGAIN: Duration = Duration::from_secs(60);

/// How long an address may take to say whether it is on Cloudflare.
const ASK_TIMEOUT: Duration = Duration::from_secs(4);

/// The way around the relay for addresses on Cloudflare, which a Worker can't connect to. Many
/// are in Cloudflare's published ranges, but companies also bring their own (Claude does), so an
/// address the Worker couldn't reach is asked itself. Everything else stays refused.
struct Around {
    /// Whether an address is on Cloudflare, and when it was asked.
    known: Mutex<HashMap<Ipv4Addr, (bool, Instant)>>,
    /// Where it is asked, over plain HTTP.
    port: u16,
}

impl Around {
    fn new(port: u16) -> Self {
        Self {
            known: Mutex::default(),
            port,
        }
    }

    fn known(&self) -> std::sync::MutexGuard<'_, HashMap<Ipv4Addr, (bool, Instant)>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `ip` was found to be on Cloudflare before.
    fn knows(&self, ip: Ipv4Addr) -> bool {
        matches!(self.known().get(&ip), Some((true, _)))
    }

    /// Whether `ip` is on Cloudflare, asking it if it wasn't a moment ago.
    async fn leads_to(&self, ip: Ipv4Addr) -> bool {
        let before = self.known().get(&ip).copied();
        match before {
            Some((true, _)) => return true,
            Some((false, at)) if at.elapsed() < ASK_AGAIN => return false,
            _ => {}
        }
        tracing::info!(
            "connection: the relay can't reach {ip}, asking it whether it is on Cloudflare"
        );
        let on = tokio::time::timeout(ASK_TIMEOUT, on_cloudflare((ip, self.port).into()))
            .await
            .is_ok_and(|r| r.unwrap_or(false));
        if on {
            tracing::info!("connection: {ip} is on Cloudflare, connecting to it directly");
        }
        let mut known = self.known();
        known.retain(|_, (on, at)| *on || at.elapsed() < ASK_AGAIN);
        known.insert(ip, (on, Instant::now()));
        on
    }
}

/// Whether a web server at `at` says that it is Cloudflare's.
async fn on_cloudflare(at: SocketAddr) -> std::io::Result<bool> {
    let mut conn = TcpStream::connect(at).await?;
    let ask = format!(
        "GET /cdn-cgi/trace HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        at.ip()
    );
    conn.write_all(ask.as_bytes()).await?;
    let mut answer = Vec::new();
    conn.take(8 * 1024).read_to_end(&mut answer).await?;
    let answer = String::from_utf8_lossy(&answer);
    let head = answer.split("\r\n\r\n").next().unwrap_or_default();
    Ok(head.lines().any(|line| {
        line.split_once(':').is_some_and(|(name, value)| {
            name.eq_ignore_ascii_case("server") && value.trim().eq_ignore_ascii_case("cloudflare")
        })
    }))
}

/// A running local SOCKS5 server whose connections go through a relay.
pub struct TcpTunnel {
    addr: SocketAddr,
    relay: watch::Sender<Arc<Relay>>,
    accepting: tokio::task::AbortHandle,
}

impl TcpTunnel {
    /// Where it listens (`127.0.0.1:<port>`).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Takes no new connections any more. Open ones go on until either side ends them.
    pub fn close(&self) {
        self.accepting.abort();
    }

    /// Sends new connections through `relay` and closes those through the one before. `false`
    /// when it is the same one.
    pub fn switch(&self, relay: &RelayConfig) -> Result<bool, EngineError> {
        let next = Relay::new(relay)?;
        Ok(self.relay.send_if_modified(|now| {
            let other = now.url != next.url || now.key != next.key;
            if other {
                *now = Arc::new(next);
            }
            other
        }))
    }
}

/// Resolves once the relay was switched; never when the [`TcpTunnel`] is only dropped.
async fn switched(relay: &mut watch::Receiver<Arc<Relay>>) {
    if relay.changed().await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// The body of a small page read with plain HTTP over the tunnel, so that it is asked from the
/// address torrent peers see. That can differ from the one a site sees when the relay fetches
/// a file.
pub async fn tunnel_get(relay: &RelayConfig, url: &Url) -> Result<String, EngineError> {
    let relay = Relay::new(relay)?;
    get(&relay, url).await.map_err(EngineError::network)
}

async fn get(relay: &Relay, url: &Url) -> Result<String, String> {
    let host = url.host_str().ok_or("no host")?;
    let mut ws = relay
        .open(host, url.port_or_known_default().unwrap_or(80))
        .await
        .map_err(|e| e.to_string())?;
    let ask = format!(
        "GET {} HTTP/1.0\r\nHost: {host}\r\nAccept: */*\r\nConnection: close\r\n\r\n",
        url.path()
    );
    ws.send(Message::binary(ask.into_bytes()))
        .await
        .map_err(|e| e.to_string())?;
    let mut answer = Vec::new();
    let read = async {
        while let Some(Ok(msg)) = ws.next().await {
            match msg {
                Message::Binary(b) => answer.extend_from_slice(&b),
                Message::Close(_) => break,
                _ => {}
            }
            if answer.len() > 64 * 1024 {
                break;
            }
        }
    };
    let _ = tokio::time::timeout(OPEN_TIMEOUT, read).await;
    let text = String::from_utf8_lossy(&answer);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("no answer")?;
    let status = head.split_whitespace().nth(1).unwrap_or("?");
    if status != "200" {
        return Err(format!("HTTP {status}"));
    }
    Ok(body.to_string())
}

/// Whether the relay, found at `addrs`, opens connections: asks it for one that carries nothing.
pub async fn tunnel_check(relay: &RelayConfig, addrs: &[SocketAddr]) -> Result<(), TunnelRefusal> {
    let relay = Relay {
        addrs: addrs.to_vec(),
        ..Relay::new(relay).map_err(|e| e.to_string())?
    };
    let mut ws = tokio::time::timeout(OPEN_TIMEOUT, relay.open("8.8.8.8", 443))
        .await
        .map_err(|_| "the relay didn't answer in time".to_string())??;
    let _ = ws.close(None).await;
    Ok(())
}

/// Starts the local SOCKS5 server. It serves until the process ends or [`TcpTunnel::close`]. Each connection through it
/// is a WebSocket to the relay, which must allow it (`TCP_TUNNEL = "on"` in the Worker's
/// settings).
pub async fn start_tcp_tunnel(relay: &RelayConfig) -> Result<TcpTunnel, EngineError> {
    start(relay, Vec::new(), None, Carried::Torrent).await
}

/// [`start_tcp_tunnel`] for the whole device, to a relay whose addresses are known: while this computer's own name
/// lookups go through the tunnel, it can't look up its way out. With `cloudflare_direct`,
/// addresses the Worker can't connect to because they are on Cloudflare are connected to directly.
pub async fn start_tcp_tunnel_at(
    relay: &RelayConfig,
    addrs: Vec<SocketAddr>,
    cloudflare_direct: bool,
) -> Result<TcpTunnel, EngineError> {
    let around = cloudflare_direct.then(|| Around::new(80));
    start(relay, addrs, around, Carried::Device).await
}

async fn start(
    relay: &RelayConfig,
    addrs: Vec<SocketAddr>,
    around: Option<Around>,
    what: Carried,
) -> Result<TcpTunnel, EngineError> {
    let around = around.map(Arc::new);
    let relay = Relay {
        addrs,
        ..Relay::new(relay)?
    };
    let (sender, relay) = watch::channel(Arc::new(relay));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|e| EngineError::network(format!("tunnel: {e}")))?;
    let addr = listener
        .local_addr()
        .map_err(|e| EngineError::network(format!("tunnel: {e}")))?;
    let accepting = tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((conn, _)) => {
                    let (relay, around) = (relay.clone(), around.clone());
                    tokio::spawn(async move {
                        if let Err(e) = serve(conn, relay, around.as_deref(), what).await {
                            tracing::debug!("tunnel connection: {e}");
                        }
                    });
                }
                Err(e) => {
                    tracing::warn!("tunnel accept: {e}");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        }
    });
    Ok(TcpTunnel {
        addr,
        relay: sender,
        accepting: accepting.abort_handle(),
    })
}

/// SOCKS5 reply codes (RFC 1928).
const REP_OK: u8 = 0;
const REP_FAILURE: u8 = 1;
const REP_REFUSED: u8 = 5;
const REP_COMMAND: u8 = 7;
const REP_ADDRESS: u8 = 8;

async fn reply(conn: &mut TcpStream, code: u8) -> std::io::Result<()> {
    conn.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await
}

fn bad(m: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, m.to_string())
}

/// One SOCKS5 client (no authentication, `CONNECT` only).
async fn serve(
    mut conn: TcpStream,
    mut relays: watch::Receiver<Arc<Relay>>,
    around: Option<&Around>,
    what: Carried,
) -> std::io::Result<()> {
    let _ = conn.set_nodelay(true);
    let mut head = [0u8; 2];
    conn.read_exact(&mut head).await?;
    if head[0] != 5 {
        return Err(bad("not SOCKS5"));
    }
    let mut methods = vec![0u8; usize::from(head[1])];
    conn.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        conn.write_all(&[5, 0xff]).await?;
        return Ok(());
    }
    conn.write_all(&[5, 0]).await?;

    let mut req = [0u8; 4];
    conn.read_exact(&mut req).await?;
    if req[0] != 5 {
        return Err(bad("not SOCKS5"));
    }
    let host = match req[3] {
        1 => {
            let mut a = [0u8; 4];
            conn.read_exact(&mut a).await?;
            Ipv4Addr::from(a).to_string()
        }
        3 => {
            let mut len = [0u8; 1];
            conn.read_exact(&mut len).await?;
            let mut name = vec![0u8; usize::from(len[0])];
            conn.read_exact(&mut name).await?;
            String::from_utf8(name).map_err(|_| bad("host name"))?
        }
        4 => {
            let mut a = [0u8; 16];
            conn.read_exact(&mut a).await?;
            Ipv6Addr::from(a).to_string()
        }
        _ => return reply(&mut conn, REP_ADDRESS).await,
    };
    let mut port = [0u8; 2];
    conn.read_exact(&mut port).await?;
    let port = u16::from_be_bytes(port);
    if req[1] != 1 {
        return reply(&mut conn, REP_COMMAND).await;
    }
    if host.is_empty() || port == 0 {
        return reply(&mut conn, REP_FAILURE).await;
    }
    let around = around.and_then(|a| Some((a, host.parse::<Ipv4Addr>().ok()?)));
    if let Some((a, ip)) = around
        && a.knows(ip)
    {
        return go_around(conn, ip, port).await;
    }
    let relay = relays.borrow_and_update().clone();
    let opened = tokio::select! {
        r = relay.open(&host, port) => r,
        () = switched(&mut relays) => Err("the relay was switched".to_string().into()),
    };
    // Without an answer the Worker may not have been asked at all.
    if !matches!(opened, Err(TunnelRefusal::Other(_))) {
        moved(what, &relay.host, 0, 0, 1);
    }
    match opened {
        Ok(ws) => {
            let count = |received: u64, sent: u64| {
                if received > 0 {
                    crate::heard::heard_from(&relay.host);
                }
                moved(what, &relay.host, received, sent, 0);
            };
            reply(&mut conn, REP_OK).await?;
            tokio::select! {
                () = pump(conn, ws, count) => {}
                () = switched(&mut relays) => {}
            }
            Ok(())
        }
        Err(e) => {
            tracing::debug!("tunnel to {host}:{port}: {e}");
            if let (TunnelRefusal::Unreachable, Some((a, ip))) = (e, around)
                && a.leads_to(ip).await
            {
                return go_around(conn, ip, port).await;
            }
            reply(&mut conn, REP_REFUSED).await
        }
    }
}

/// Carries a connection directly instead of through the relay.
async fn go_around(mut conn: TcpStream, ip: Ipv4Addr, port: u16) -> std::io::Result<()> {
    match tokio::time::timeout(OPEN_TIMEOUT, TcpStream::connect((ip, port))).await {
        Ok(Ok(site)) => {
            let _ = site.set_nodelay(true);
            reply(&mut conn, REP_OK).await?;
            let (near_rd, near_wr) = conn.into_split();
            let (far_rd, far_wr) = site.into_split();
            tokio::try_join!(
                carry(near_rd, far_wr, |n| moved(Carried::Around, "", 0, n, 0)),
                carry(far_rd, near_wr, |n| moved(Carried::Around, "", n, 0, 0)),
            )?;
            Ok(())
        }
        _ => reply(&mut conn, REP_REFUSED).await,
    }
}

/// Passes bytes one way until their side ends, and tells how many as they go.
async fn carry(
    mut from: impl AsyncRead + Unpin,
    mut to: impl AsyncWrite + Unpin,
    count: impl Fn(u64),
) -> std::io::Result<()> {
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = from.read(&mut buf).await?;
        if n == 0 {
            return to.shutdown().await;
        }
        to.write_all(&buf[..n]).await?;
        count(n as u64);
    }
}

/// Passes bytes both ways until either side ends. `count` is told how many came from `ws` and
/// how many went there.
async fn pump<S>(conn: TcpStream, ws: WebSocketStream<S>, count: impl Fn(u64, u64))
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut ws_tx, mut ws_rx) = ws.split();
    let (mut rd, mut wr) = conn.into_split();
    let up = async {
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = match rd.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            if ws_tx
                .send(Message::binary(buf[..n].to_vec()))
                .await
                .is_err()
            {
                break;
            }
            count(0, n as u64);
        }
        let _ = ws_tx.close().await;
    };
    let down = async {
        while let Some(msg) = ws_rx.next().await {
            match msg {
                Ok(Message::Binary(b)) => {
                    count(b.len() as u64, 0);
                    if wr.write_all(&b).await.is_err() {
                        break;
                    }
                }
                Ok(Message::Close(_)) | Err(_) => break,
                Ok(_) => {}
            }
        }
        let _ = wr.shutdown().await;
    };
    tokio::select! {
        () = up => {}
        () = down => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

    /// What the fake Worker saw.
    #[derive(Default)]
    struct Seen {
        uri: Option<String>,
        key: Option<String>,
    }

    /// A stand-in for the Worker: checks nothing, connects where asked, says "ok", pipes.
    // The handshake callback's error type is tungstenite's (a whole HTTP response).
    #[allow(clippy::result_large_err)]
    async fn fake_worker(seen: Arc<Mutex<Seen>>) -> SocketAddr {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((conn, _)) = listener.accept().await {
                let seen = seen.clone();
                tokio::spawn(async move {
                    let target = Arc::new(Mutex::new(None::<(String, u16)>));
                    let t = target.clone();
                    let cb =
                        move |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
                            let mut s = seen.lock().unwrap();
                            s.uri = Some(req.uri().to_string());
                            s.key = req
                                .headers()
                                .get("x-proxy-key")
                                .and_then(|v| v.to_str().ok())
                                .map(str::to_string);
                            let url = Url::parse(&format!("http://x{}", req.uri())).unwrap();
                            let q = |k: &str| {
                                url.query_pairs()
                                    .find(|(n, _)| n == k)
                                    .map(|(_, v)| v.to_string())
                            };
                            *t.lock().unwrap() =
                                Some((q("host").unwrap(), q("port").unwrap().parse().unwrap()));
                            Ok(resp)
                        };
                    let mut ws = tokio_tungstenite::accept_hdr_async(conn, cb).await.unwrap();
                    let (host, port) = target.lock().unwrap().clone().unwrap();
                    match TcpStream::connect((host.as_str(), port)).await {
                        Ok(peer) => {
                            ws.send(Message::text("ok")).await.unwrap();
                            pump(peer, ws, |_, _| ()).await;
                        }
                        Err(_) => {
                            let _ = ws.close(None).await;
                        }
                    }
                });
            }
        });
        addr
    }

    async fn echo_server() -> SocketAddr {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let (mut r, mut w) = c.split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                });
            }
        });
        addr
    }

    /// SOCKS5 CONNECT to an IPv4 address; returns the reply code.
    async fn socks_connect(proxy: SocketAddr, target: SocketAddr) -> (TcpStream, u8) {
        let mut c = TcpStream::connect(proxy).await.unwrap();
        c.write_all(&[5, 1, 0]).await.unwrap();
        let mut m = [0u8; 2];
        c.read_exact(&mut m).await.unwrap();
        assert_eq!(m, [5, 0]);
        let SocketAddr::V4(t) = target else {
            panic!("IPv4 expected")
        };
        let mut req = vec![5, 1, 0, 1];
        req.extend_from_slice(&t.ip().octets());
        req.extend_from_slice(&t.port().to_be_bytes());
        c.write_all(&req).await.unwrap();
        let mut rep = [0u8; 10];
        c.read_exact(&mut rep).await.unwrap();
        (c, rep[1])
    }

    #[tokio::test]
    async fn carries_a_connection_through_the_relay() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let worker = fake_worker(seen.clone()).await;
        let echo = echo_server().await;
        let socks = start_tcp_tunnel(&RelayConfig {
            exclude: Vec::new(),
            strict: false,
            url: format!("http://{worker}/"),
            key: "s3cret".into(),
        })
        .await
        .unwrap();

        let (mut c, code) = socks_connect(socks.addr(), echo).await;
        assert_eq!(code, REP_OK);
        let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        c.write_all(b"hello").await.unwrap();
        c.write_all(&big).await.unwrap();
        let mut back = vec![0u8; 5 + big.len()];
        c.read_exact(&mut back).await.unwrap();
        assert_eq!(&back[..5], b"hello");
        assert_eq!(&back[5..], &big[..]);

        let s = seen.lock().unwrap();
        assert_eq!(s.key.as_deref(), Some("s3cret"));
        let uri = s.uri.clone().unwrap();
        assert!(uri.starts_with("/tcp?host=127.0.0.1&port="), "{uri}");
    }

    /// A name that can't be looked up: only the given address leads there.
    #[tokio::test]
    async fn a_relay_at_a_known_address_and_closing() {
        let worker = fake_worker(Arc::default()).await;
        let echo = echo_server().await;
        let cfg = RelayConfig {
            url: "http://relay.invalid/".into(),
            ..Default::default()
        };
        let tunnel = start_tcp_tunnel_at(&cfg, vec![worker], true).await.unwrap();
        let (mut c, code) = socks_connect(tunnel.addr(), echo).await;
        assert_eq!(code, REP_OK);
        tunnel.close();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(TcpStream::connect(tunnel.addr()).await.is_err());
        let mut one = [0u8; 1];
        c.write_all(b"a").await.unwrap();
        c.read_exact(&mut one).await.unwrap();
        assert_eq!(&one, b"a");
    }

    /// A Worker that connects nowhere, as for addresses on Cloudflare.
    async fn worker_that_reaches_nothing() -> SocketAddr {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((conn, _)) = listener.accept().await {
                let mut ws = tokio_tungstenite::accept_async(conn).await.unwrap();
                let _ = ws.close(None).await;
            }
        });
        addr
    }

    /// A web server that names itself `name`.
    async fn web_server(name: &'static str) -> u16 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = listener.accept().await {
                let mut asked = [0u8; 1024];
                let _ = c.read(&mut asked).await;
                let answer = format!("HTTP/1.1 403 Forbidden\r\nServer: {name}\r\n\r\nno");
                let _ = c.write_all(answer.as_bytes()).await;
            }
        });
        port
    }

    #[tokio::test]
    async fn only_addresses_on_cloudflare_go_around_the_relay() {
        let echo = echo_server().await;
        let cfg = RelayConfig {
            url: format!("http://{}/", worker_that_reaches_nothing().await),
            ..Default::default()
        };
        for (around, expected) in [
            (Some(web_server("cloudflare").await), REP_OK),
            (Some(web_server("nginx").await), REP_REFUSED),
            // Blocked, or a torrent's tunnel.
            (None, REP_REFUSED),
        ] {
            let around = around.map(Around::new);
            let tunnel = start(&cfg, Vec::new(), around, Carried::Device)
                .await
                .unwrap();
            // The second time it is known.
            for _ in 0..2 {
                let (mut c, code) = socks_connect(tunnel.addr(), echo).await;
                assert_eq!(code, expected);
                if code == REP_OK {
                    let mut one = [0u8; 1];
                    c.write_all(b"a").await.unwrap();
                    c.read_exact(&mut one).await.unwrap();
                    assert_eq!(&one, b"a");
                }
            }
        }
        let counted = crate::traffic::take_traffic();
        let around = counted.iter().find(|m| m.what == Carried::Around);
        let around = around.expect("counted");
        assert_eq!((around.received, around.sent, around.requests), (2, 2, 0));
    }

    /// A relay that is down says nothing about the address: it must not be connected to directly.
    #[tokio::test]
    async fn a_relay_that_is_down_is_no_reason_to_go_around_it() {
        let closed = {
            let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            l.local_addr().unwrap()
        };
        let cfg = RelayConfig {
            url: format!("http://{closed}/"),
            ..Default::default()
        };
        let around = Around::new(web_server("cloudflare").await);
        let tunnel = start(&cfg, Vec::new(), Some(around), Carried::Device)
            .await
            .unwrap();
        let (_c, code) = socks_connect(tunnel.addr(), echo_server().await).await;
        assert_eq!(code, REP_REFUSED);
    }

    /// Claude's address is Anthropic's own but on Cloudflare; GitHub's isn't on Cloudflare.
    #[tokio::test]
    #[ignore = "asks real servers"]
    async fn real_cloudflare() {
        for (host, expected) in [("claude.ai", true), ("github.com", false)] {
            let mut found = tokio::net::lookup_host((host, 80)).await.unwrap();
            let at = found.find(SocketAddr::is_ipv4).unwrap();
            let on = on_cloudflare(at).await.unwrap();
            println!("{host} at {at}: on Cloudflare = {on}");
            assert_eq!(on, expected, "{host} at {at}");
        }
    }

    #[tokio::test]
    async fn says_why_the_worker_refuses() {
        for (why, expected) in [
            ("tunnel-off", TunnelRefusal::Off),
            ("key", TunnelRefusal::Key),
        ] {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                let (mut c, _) = listener.accept().await.unwrap();
                let mut asked = [0u8; 4096];
                let _ = c.read(&mut asked).await;
                let answer = format!(
                    "HTTP/1.1 403 Forbidden\r\nx-relay-error: {why}\r\ncontent-length: 0\r\n\r\n"
                );
                c.write_all(answer.as_bytes()).await.unwrap();
                let _ = c.read(&mut asked).await;
            });
            let cfg = RelayConfig {
                url: "http://relay.invalid/".into(),
                ..Default::default()
            };
            assert_eq!(tunnel_check(&cfg, &[addr]).await, Err(expected));
        }
    }

    #[tokio::test]
    async fn switching_the_relay_moves_every_connection() {
        let cfg = |worker: SocketAddr| RelayConfig {
            url: format!("http://{worker}/"),
            ..Default::default()
        };
        let (seen, seen2) = (Arc::default(), Arc::new(Mutex::new(Seen::default())));
        let (first, second) = (fake_worker(seen).await, fake_worker(seen2.clone()).await);
        let echo = echo_server().await;
        let tunnel = start_tcp_tunnel(&cfg(first)).await.unwrap();
        let (mut old, code) = socks_connect(tunnel.addr(), echo).await;
        assert_eq!(code, REP_OK);

        assert!(!tunnel.switch(&cfg(first)).unwrap());
        let mut one = [0u8; 1];
        old.write_all(b"a").await.unwrap();
        old.read_exact(&mut one).await.unwrap();
        assert_eq!(&one, b"a");

        assert!(tunnel.switch(&cfg(second)).unwrap());
        let closed = tokio::time::timeout(Duration::from_secs(10), old.read(&mut one)).await;
        assert!(matches!(closed.unwrap(), Ok(0) | Err(_)));

        let (mut new, code) = socks_connect(tunnel.addr(), echo).await;
        assert_eq!(code, REP_OK);
        assert!(seen2.lock().unwrap().uri.is_some());
        // Dropping the handle ends nothing.
        drop(tunnel);
        new.write_all(b"b").await.unwrap();
        new.read_exact(&mut one).await.unwrap();
        assert_eq!(&one, b"b");
    }

    #[tokio::test]
    async fn reads_a_page_from_where_peers_see_it() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut c, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = c.read(&mut buf).await.unwrap();
            c.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\n203.0.113.7\n")
                .await
                .unwrap();
        });
        let relay = Relay::new(&RelayConfig {
            url: format!("http://{}/", fake_worker(Arc::default()).await),
            ..Default::default()
        })
        .unwrap();
        let page = Url::parse(&format!("http://{addr}/ip")).unwrap();
        assert_eq!(get(&relay, &page).await.as_deref(), Ok("203.0.113.7\n"));
    }

    #[tokio::test]
    async fn reports_a_refused_connection() {
        let worker = fake_worker(Arc::default()).await;
        // A port nobody listens on.
        let closed = {
            let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            l.local_addr().unwrap()
        };
        let socks = start_tcp_tunnel(&RelayConfig {
            exclude: Vec::new(),
            strict: false,
            url: format!("http://{worker}/"),
            key: String::new(),
        })
        .await
        .unwrap();
        let (_c, code) = socks_connect(socks.addr(), closed).await;
        assert_eq!(code, REP_REFUSED);
    }

    #[test]
    fn relay_addresses() {
        let r = Relay::new(&RelayConfig {
            exclude: Vec::new(),
            strict: false,
            url: "https://dl.me.workers.dev/?key=x".into(),
            key: " k ".into(),
        })
        .unwrap();
        assert_eq!(r.url.as_str(), "wss://dl.me.workers.dev/tcp?key=x");
        assert_eq!((r.host.as_str(), r.port), ("dl.me.workers.dev", 443));
        assert!(r.tls.is_some());
        assert_eq!(r.key.as_deref(), Some("k"));
        let plain = Relay::new(&RelayConfig {
            exclude: Vec::new(),
            strict: false,
            url: "http://127.0.0.1:8787/relay/".into(),
            key: String::new(),
        })
        .unwrap();
        assert_eq!(plain.url.as_str(), "ws://127.0.0.1:8787/relay/tcp");
        assert!(plain.tls.is_none() && plain.key.is_none());
        assert!(
            Relay::new(&RelayConfig {
                exclude: Vec::new(),
                strict: false,
                url: "ftp://x/".into(),
                key: String::new()
            })
            .is_err()
        );
    }
}

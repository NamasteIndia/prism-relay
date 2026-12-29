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

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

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
    tls: Option<(tokio_rustls::TlsConnector, rustls::pki_types::ServerName<'static>)>,
    key: Option<String>,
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
        })
    }

    /// A WebSocket the Worker has connected to `host:port`.
    async fn open(&self, host: &str, port: u16) -> Result<Ws, String> {
        let mut url = self.url.clone();
        url.query_pairs_mut()
            .append_pair("host", host)
            .append_pair("port", &port.to_string());
        let tcp = TcpStream::connect((self.host.as_str(), self.port))
            .await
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
            .map_err(|e| format!("WebSocket to the relay: {e}"))?;
        match tokio::time::timeout(OPEN_TIMEOUT, ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) if t.as_str() == "ok" => {
                crate::heard::heard_from(&self.host);
                Ok(ws)
            }
            Ok(Some(Ok(Message::Close(f)))) => Err(format!(
                "the relay couldn't connect: {}",
                f.map(|f| f.reason.as_str().to_string()).unwrap_or_default()
            )),
            Ok(Some(Err(e))) => Err(e.to_string()),
            Ok(_) => Err("the relay closed the connection".into()),
            Err(_) => Err("the relay didn't connect in time".into()),
        }
    }
}

/// A running local SOCKS5 server whose connections go through a relay.
pub struct TcpTunnel {
    addr: SocketAddr,
    relay: watch::Sender<Arc<Relay>>,
}

impl TcpTunnel {
    /// Where it listens (`127.0.0.1:<port>`).
    pub fn addr(&self) -> SocketAddr {
        self.addr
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
        .await?;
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

/// Starts the local SOCKS5 server. It serves until the process ends. Each connection through it
/// is a WebSocket to the relay, which must allow it (`TCP_TUNNEL = "on"` in the Worker's
/// settings).
pub async fn start_tcp_tunnel(relay: &RelayConfig) -> Result<TcpTunnel, EngineError> {
    let (sender, relay) = watch::channel(Arc::new(Relay::new(relay)?));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|e| EngineError::network(format!("tunnel: {e}")))?;
    let addr = listener
        .local_addr()
        .map_err(|e| EngineError::network(format!("tunnel: {e}")))?;
    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((conn, _)) => {
                    let relay = relay.clone();
                    tokio::spawn(async move {
                        if let Err(e) = serve(conn, relay).await {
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
    let relay = relays.borrow_and_update().clone();
    let opened = tokio::select! {
        r = relay.open(&host, port) => r,
        () = switched(&mut relays) => Err("the relay was switched".into()),
    };
    match opened {
        Ok(ws) => {
            reply(&mut conn, REP_OK).await?;
            tokio::select! {
                () = pump(conn, ws, || crate::heard::heard_from(&relay.host)) => {}
                () = switched(&mut relays) => {}
            }
            Ok(())
        }
        Err(e) => {
            tracing::debug!("tunnel to {host}:{port}: {e}");
            reply(&mut conn, REP_REFUSED).await
        }
    }
}

/// Passes bytes both ways until either side ends. `heard` is called for all that come from `ws`.
async fn pump<S>(conn: TcpStream, ws: WebSocketStream<S>, heard: impl Fn())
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
            if ws_tx.send(Message::binary(buf[..n].to_vec())).await.is_err() {
                break;
            }
        }
        let _ = ws_tx.close().await;
    };
    let down = async {
        while let Some(msg) = ws_rx.next().await {
            match msg {
                Ok(Message::Binary(b)) => {
                    heard();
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
    use std::sync::Mutex;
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
                    let cb = move |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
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
                            pump(peer, ws, || ()).await;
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

//! Downloads through a relay (`RelayConfig`), with a stand-in for the Cloudflare Worker.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use common::*;
use prism_engine::{
    DownloadEvent, Engine, EngineConfig, EngineError, HttpMethod, RelayConfig, Url,
};
use prism_testserver::expected_sha256;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

struct FakeRelay {
    url: String,
    /// Requests it received.
    hits: Arc<AtomicU32>,
}

/// Answers the first `failures` requests with `status` (and `extra` headers), then fetches what
/// it is asked for, as the Worker does.
async fn fake_relay(failures: u32, status: u16, extra: &'static str) -> FakeRelay {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicU32::new(0));
    let counter = hits.clone();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    tokio::spawn(async move {
        while let Ok((conn, _)) = listener.accept().await {
            let fail = counter.fetch_add(1, Ordering::SeqCst) < failures;
            tokio::spawn(answer(
                conn,
                client.clone(),
                fail.then_some((status, extra)),
            ));
        }
    });
    FakeRelay { url, hits }
}

/// One request per connection.
async fn answer(mut conn: TcpStream, client: reqwest::Client, fail: Option<(u16, &str)>) {
    let mut head = Vec::new();
    let mut buf = [0u8; 4096];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        match conn.read(&mut buf).await {
            Ok(n) if n > 0 => head.extend_from_slice(&buf[..n]),
            _ => return,
        }
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    if let Some((status, extra)) = fail {
        let r = format!(
            "HTTP/1.1 {status} No\r\n{extra}Content-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let _ = conn.write_all(r.as_bytes()).await;
        return;
    }
    let path = head.split(' ').nth(1).unwrap();
    let asked = Url::parse(&format!("http://relay{path}")).unwrap();
    let (_, target) = asked.query_pairs().find(|(k, _)| k == "url").unwrap();
    let mut req = client.get(target.as_ref());
    for line in head.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':')
            && matches!(k.to_ascii_lowercase().as_str(), "range" | "if-range")
        {
            req = req.header(k, v.trim());
        }
    }
    let mut resp = req.send().await.unwrap();
    let mut out = format!("HTTP/1.1 {} X\r\n", resp.status().as_u16());
    for k in ["content-length", "content-range", "accept-ranges", "etag"] {
        if let Some(v) = resp.headers().get(k) {
            out += &format!("{k}: {}\r\n", v.to_str().unwrap());
        }
    }
    out += "Connection: close\r\n\r\n";
    if conn.write_all(out.as_bytes()).await.is_err() {
        return;
    }
    while let Ok(Some(chunk)) = resp.chunk().await {
        if conn.write_all(&chunk).await.is_err() {
            return;
        }
    }
}

fn engine_with(relay: &FakeRelay, strict: bool) -> Engine {
    Engine::new(EngineConfig {
        relay: Some(RelayConfig {
            url: relay.url.clone(),
            strict,
            ..Default::default()
        }),
        ..EngineConfig::default()
    })
}

fn bypassed(events: &std::sync::Mutex<Vec<DownloadEvent>>) -> bool {
    events
        .lock()
        .unwrap()
        .iter()
        .any(|e| matches!(e, DownloadEvent::RelayBypassed { .. }))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_passing_relay_failure_does_not_send_the_download_direct() {
    let srv = default_server().await;
    let relay = fake_relay(2, 503, "").await;
    let dir = tempfile::tempdir().unwrap();
    let h = engine_with(&relay, false).start(
        request(&srv.url("/file/a.bin?size=300000&seed=5"), dir.path(), 1),
        None,
        vec![],
    );
    let events = collect_events(&h);
    let done = wait(&h, 60).await.unwrap();
    assert_eq!(sha256_file(&done.path), expected_sha256(5, 300_000));
    assert!(!bypassed(&events), "went direct after two failures");
    assert!(relay.hits.load(Ordering::SeqCst) >= 3);
    // The failed requests count towards the Worker's limit too.
    let links = prism_engine::take_traffic();
    let links = links.iter().find(|m| m.what == prism_engine::Carried::Link);
    let links = links.expect("counted");
    assert!(
        links.received >= 300_000 && links.requests >= 3,
        "{links:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_relay_that_keeps_failing_is_skipped() {
    let srv = default_server().await;
    let relay = fake_relay(u32::MAX, 503, "").await;
    let dir = tempfile::tempdir().unwrap();
    let h = engine_with(&relay, false).start(
        request(&srv.url("/file/a.bin?size=300000&seed=6"), dir.path(), 1),
        None,
        vec![],
    );
    let events = collect_events(&h);
    let done = wait(&h, 60).await.unwrap();
    assert_eq!(sha256_file(&done.path), expected_sha256(6, 300_000));
    assert!(bypassed(&events));
    assert_eq!(relay.hits.load(Ordering::SeqCst), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn strict_mode_never_connects_directly() {
    let srv = default_server().await;
    let dir = tempfile::tempdir().unwrap();
    let link = srv.url("/file/a.bin?size=300000&seed=7");

    // The relay keeps failing.
    let relay = fake_relay(u32::MAX, 503, "").await;
    let mut req = request(&link, dir.path(), 4);
    req.max_retries = Some(1);
    let h = engine_with(&relay, true).start(req, None, vec![]);
    let err = wait(&h, 60).await.unwrap_err();
    assert_eq!(err, EngineError::Http { status: 503 });

    // It refuses the key: said so, and not tried again.
    let relay = fake_relay(u32::MAX, 403, "x-relay-error: key\r\n").await;
    let h = engine_with(&relay, true).start(request(&link, dir.path(), 4), None, vec![]);
    let err = wait(&h, 60).await.unwrap_err();
    assert!(err.user_message().contains("key"), "{err:?}");
    assert_eq!(relay.hits.load(Ordering::SeqCst), 1);

    // It can't carry a POST.
    let relay = fake_relay(0, 200, "").await;
    let mut req = request(&link, dir.path(), 4);
    req.method = HttpMethod::Post;
    req.body = Some("a=b".into());
    let h = engine_with(&relay, true).start(req, None, vec![]);
    let err = wait(&h, 60).await.unwrap_err();
    assert!(matches!(err, EngineError::Unsupported { .. }), "{err:?}");
    assert_eq!(relay.hits.load(Ordering::SeqCst), 0);

    assert!(srv.stats().requests.is_empty(), "connected directly");

    // Working, it downloads.
    let relay = fake_relay(0, 200, "").await;
    let h = engine_with(&relay, true).start(request(&link, dir.path(), 4), None, vec![]);
    let done = wait(&h, 60).await.unwrap();
    assert_eq!(sha256_file(&done.path), expected_sha256(7, 300_000));
}

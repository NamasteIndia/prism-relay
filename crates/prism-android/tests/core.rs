//! The list around the engine, against the local test server.

use std::path::Path;
use std::time::{Duration, Instant};

use prism_android::Core;
use prism_testserver::{ServerConfig, TestServer, expected_sha256, sha256_hex};
use serde_json::{Value, json};
use tokio::runtime::Runtime;

fn server() -> (Runtime, TestServer) {
    let rt = Runtime::new().unwrap();
    let s = rt
        .block_on(TestServer::start(ServerConfig::default()))
        .unwrap();
    (rt, s)
}

fn core(dir: &Path) -> Core {
    Core::new(dir.join("data"), dir.join("files")).unwrap()
}

fn call(c: &Core, v: Value) -> Value {
    serde_json::from_str(&c.call(&v.to_string())).unwrap()
}

fn item(c: &Core) -> Value {
    call(c, json!({"do": "state"}))["items"][0].clone()
}

fn until(c: &Core, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
    let began = Instant::now();
    loop {
        let i = item(c);
        if ok(&i) {
            return i;
        }
        assert!(began.elapsed() < Duration::from_secs(40), "{what}: {i}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn check_file(i: &Value, seed: u64, size: u64) {
    let bytes = std::fs::read(i["path"].as_str().unwrap()).unwrap();
    assert_eq!(bytes.len() as u64, size);
    assert_eq!(sha256_hex(&bytes), expected_sha256(seed, size));
}

#[test]
fn a_download_waits_until_it_may_run() {
    let (_rt, s) = server();
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path());
    let url = s.url("/file/a.bin?size=3M&seed=5");
    assert!(call(&c, json!({"do": "add", "url": url}))["id"].is_string());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(item(&c)["status"], "waiting");
    call(&c, json!({"do": "run"}));
    let i = until(&c, "finishes", |i| i["status"] == "done");
    assert_eq!(i["name"], "a.bin");
    check_file(&i, 5, 3 << 20);
}

#[test]
fn held_downloads_go_on_after_a_restart() {
    let (_rt, s) = server();
    let dir = tempfile::tempdir().unwrap();
    let size = 12 << 20;
    let url = s.url("/file/b.bin?size=12M&seed=9&throttle=400K");
    {
        let c = core(dir.path());
        call(&c, json!({"do": "add", "url": url}));
        call(&c, json!({"do": "run"}));
        until(&c, "starts", |i| i["downloaded"].as_u64() > Some(1 << 20));
        call(&c, json!({"do": "hold"}));
        assert_eq!(item(&c)["status"], "waiting");
    }
    let c = core(dir.path());
    let before = item(&c)["downloaded"].as_u64().unwrap();
    assert!(before > 1 << 20 && before < size, "{before}");
    s.reset_stats();
    call(&c, json!({"do": "run"}));
    let i = until(&c, "finishes", |i| i["status"] == "done");
    check_file(&i, 9, size);
}

#[test]
fn pause_resume_and_remove() {
    let (_rt, s) = server();
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path());
    let url = s.url("/file/c.bin?size=8M&seed=2&throttle=400K");
    let id = call(&c, json!({"do": "add", "url": url}))["id"].clone();
    call(&c, json!({"do": "run"}));
    until(&c, "starts", |i| i["downloaded"].as_u64() > Some(0));
    call(&c, json!({"do": "pause", "id": id}));
    assert_eq!(item(&c)["status"], "paused");
    // At once, while the engine still lets go of the file.
    call(&c, json!({"do": "resume", "id": id}));
    let i = until(&c, "finishes", |i| i["status"] == "done");
    check_file(&i, 2, 8 << 20);
    call(&c, json!({"do": "remove", "id": id}));
    assert!(Path::new(i["path"].as_str().unwrap()).exists());
    assert_eq!(call(&c, json!({"do": "state"}))["items"], json!([]));
}

#[test]
fn links_and_errors() {
    let (_rt, s) = server();
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path());
    for bad in ["", "hello", "magnet:?xt=urn:btih:abc", "file:///etc/hosts"] {
        assert_eq!(
            call(&c, json!({"do": "add", "url": bad}))["error"],
            "notALink"
        );
    }
    call(&c, json!({"do": "add", "url": s.url("/status/404")}));
    call(&c, json!({"do": "run"}));
    let i = until(&c, "fails", |i| i["status"] == "failed");
    assert!(i["error"].as_str().unwrap().contains("404"), "{i}");
}

#[test]
fn the_key_stays_out_of_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path());
    let settings = json!({"relayOn": true, "relayUrl": "https://a.b.workers.dev/", "relayKey": "s3cret", "relayStrict": true});
    call(&c, json!({"do": "saveSettings", "settings": settings}));
    let state = call(&c, json!({"do": "state"}));
    assert_eq!(state["relayOn"], true);
    assert!(!state.to_string().contains("s3cret"));
    drop(c);
    assert_eq!(call(&core(dir.path()), json!({"do": "settings"})), settings);
}

#[test]
fn a_server_that_is_no_relay_is_named_as_such() {
    let (_rt, s) = server();
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path());
    let ask = |url: &str| call(&c, json!({"do": "check", "url": url, "key": "k"}))["state"].clone();
    assert_eq!(ask(&s.url("/status/500")), "error");
    assert_eq!(ask("http://127.0.0.1:9/"), "unreachable");
    assert_eq!(ask("not an address"), "address");
}

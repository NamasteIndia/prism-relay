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
    let settings = json!({
        "relayOn": true, "relayUrl": "https://a.b.workers.dev/", "relayKey": "s3cret", "relayStrict": true,
        "relayRegions": [{"id": "tokyo", "url": "https://prism-relay-tokyo.b.workers.dev/"}], "relayRegion": "tokyo",
        "connections": 8, "speedLimit": 0, "wifiOnly": false, "chargingOnly": false,
    });
    call(&c, json!({"do": "saveSettings", "settings": settings}));
    let state = call(&c, json!({"do": "state"}));
    assert_eq!(state["relayOn"], true);
    assert_eq!(state["region"], "tokyo");
    let add = json!({"do": "add", "url": "https://a.test/f.zip", "cookies": "sid=s3cret", "referer": "https://a.test/"});
    call(&c, add);
    assert!(
        !call(&c, json!({"do": "state"}))
            .to_string()
            .contains("s3cret")
    );
    assert!(!state.to_string().contains("s3cret"));
    drop(c);
    let kept = call(&core(dir.path()), json!({"do": "settings"}));
    for (name, value) in settings.as_object().unwrap() {
        assert_eq!(&kept[name], value, "{name}");
    }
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

#[test]
fn a_download_waits_for_wifi() {
    let (_rt, s) = server();
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path());
    let wifi = |on: bool| {
        call(
            &c,
            json!({"do": "conditions", "wifi": on, "charging": false}),
        )
    };
    let url = s.url("/file/w.bin?size=6M&seed=4&throttle=400K");
    wifi(false);
    call(&c, json!({"do": "add", "url": url, "itemWifiOnly": true}));
    call(&c, json!({"do": "run"}));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(item(&c)["status"], "waiting");
    assert_eq!(item(&c)["waitsFor"], "wifi");
    wifi(true);
    until(&c, "starts", |i| i["downloaded"].as_u64() > Some(1 << 20));
    wifi(false);
    assert_eq!(item(&c)["status"], "waiting");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(item(&c)["status"], "waiting");
    wifi(true);
    let i = until(&c, "finishes", |i| i["status"] == "done");
    check_file(&i, 4, 6 << 20);
}

#[test]
fn what_the_browser_knows_reaches_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path());
    let site = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/f.bin", site.local_addr().unwrap());
    call(
        &c,
        json!({
            "do": "add", "url": url, "name": "shown.bin", "cookies": "sid=7",
            "referer": "https://a.test/page", "userAgent": "Mobile/1",
        }),
    );
    assert_eq!(item(&c)["name"], "shown.bin");
    call(&c, json!({"do": "run"}));
    let (mut from, _) = site.accept().unwrap();
    from.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut head = Vec::new();
    let mut buf = [0; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = std::io::Read::read(&mut from, &mut buf).unwrap();
        assert!(n > 0);
        head.extend_from_slice(&buf[..n]);
    }
    let head = String::from_utf8(head).unwrap().to_lowercase();
    for line in [
        "cookie: sid=7",
        "referer: https://a.test/page",
        "user-agent: mobile/1",
    ] {
        assert!(head.contains(line), "{line} in {head}");
    }
}

#[test]
fn a_stream_is_refused_in_strict_mode() {
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path());
    let settings = json!({"relayOn": true, "relayUrl": "https://a.b.workers.dev/", "relayKey": "k", "relayStrict": true});
    call(&c, json!({"do": "saveSettings", "settings": settings}));
    call(
        &c,
        json!({"do": "add", "url": "https://a.test/video/master.m3u8?x=1"}),
    );
    call(&c, json!({"do": "run"}));
    let i = item(&c);
    assert_eq!(i["status"], "failed");
    assert!(i["error"].as_str().unwrap().contains("strict"), "{i}");
}

#[test]
fn a_night_download_waits_for_the_night() {
    let (_rt, s) = server();
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path());
    call(
        &c,
        json!({"do": "conditions", "wifi": true, "charging": true, "night": false}),
    );
    let url = s.url("/file/n.bin?size=1M&seed=4");
    call(&c, json!({"do": "add", "url": url, "itemNightOnly": true}));
    call(&c, json!({"do": "run"}));
    std::thread::sleep(Duration::from_millis(300));
    let i = item(&c);
    assert_eq!(
        (&i["status"], &i["waitsFor"]),
        (&json!("waiting"), &json!("night"))
    );
    call(
        &c,
        json!({"do": "conditions", "wifi": true, "charging": true, "night": true}),
    );
    check_file(
        &until(&c, "finishes", |i| i["status"] == "done"),
        4,
        1 << 20,
    );
}

#[test]
fn servers_are_kept_without_showing_their_links() {
    let dir = tempfile::tempdir().unwrap();
    {
        let c = core(dir.path());
        assert!(call(&c, json!({"do": "addServers", "text": "hello"}))["error"].is_string());
        let text = "trojan://secret@a.example:443#Home\nvless://d342d11e-d424-4583-b36e-524ab1f0afa4@b.example:8443#Work";
        assert_eq!(
            call(&c, json!({"do": "addServers", "text": text}))["added"],
            2
        );
        // Settings that name only some keep the rest.
        call(
            &c,
            json!({"do": "saveSettings", "settings": {"wifiOnly": true, "server": 1}}),
        );
    }
    let c = core(dir.path());
    let all = call(&c, json!({"do": "servers"}));
    assert_eq!(all["chosen"], 1);
    assert_eq!(all["servers"][0]["name"], "Home");
    assert_eq!(all["servers"][1]["address"], "b.example:8443");
    assert!(!all.to_string().contains("secret"));
    call(&c, json!({"do": "removeServer", "n": 0}));
    let all = call(&c, json!({"do": "servers"}));
    assert_eq!(
        (&all["chosen"], &all["servers"][0]["name"]),
        (&json!(0), &json!("Work"))
    );
}

#[test]
fn torrents_are_told_from_files() {
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path());
    let magnet = "magnet:?xt=urn:btih:c9e15763f722f23e98a29decdfae341b98d53056&dn=Film";
    assert!(call(&c, json!({"do": "add", "url": magnet}))["id"].is_string());
    let i = item(&c);
    assert_eq!((&i["torrent"], &i["name"]), (&json!(true), &json!("Film")));
    assert!(call(&c, json!({"do": "add", "url": "magnet:?dn=x"}))["error"].is_string());
}

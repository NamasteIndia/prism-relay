//! V2Ray servers (Settings › V2Ray): reading `vless://`, `vmess://` and `trojan://` links, and the
//! configuration for the engine, Xray, that connects to them. `manager::v2ray` installs and runs it.

use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use std::collections::HashMap;
use url::Url;

/// The Xray release this version of the app was made for. Newer ones drop settings now and then
/// (26.x stopped reading `vnext`), so the engine changes only together with [`config`].
pub const ENGINE_VERSION: &str = "26.12.22";

/// The file of that release for this computer.
pub fn engine_asset() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("Xray-windows-64.zip"),
        ("windows", "aarch64") => Some("Xray-windows-arm64-v8a.zip"),
        _ => None,
    }
}

/// A server read from its link.
#[derive(Debug, Clone, PartialEq)]
pub struct Server {
    pub name: String,
    /// `vless`, `vmess` or `trojan`.
    pub kind: &'static str,
    /// `host:port`
    pub address: String,
    /// Xray's description of the connection to it.
    outbound: Value,
}

/// The links in pasted text: one a line, or all of them in base64, as subscriptions give them.
pub fn links_in(text: &str) -> Vec<String> {
    let split = |t: &str| -> Vec<String> {
        t.split_whitespace()
            .filter(|l| l.contains("://"))
            .map(str::to_string)
            .collect()
    };
    let found = split(text);
    if !found.is_empty() {
        return found;
    }
    base64_text(text).map(|t| split(&t)).unwrap_or_default()
}

pub fn parse(link: &str) -> Result<Server, String> {
    let link = link.trim();
    match link.split_once("://").map(|(s, _)| s.to_ascii_lowercase()) {
        Some(s) if s == "vless" => parse_url(link, "vless"),
        Some(s) if s == "trojan" => parse_url(link, "trojan"),
        Some(s) if s == "vmess" => parse_vmess(link),
        _ => Err("Only vless://, vmess:// and trojan:// links work".into()),
    }
}

/// The engine's whole configuration: a proxy for this computer only that leads to `server`.
pub fn config(server: &Server, port: u16) -> Value {
    json!({
        "log": {"loglevel": "warning", "access": "none"},
        "inbounds": [{
            "listen": "127.0.0.1",
            "port": port,
            // SOCKS5 and HTTP on the same port.
            "protocol": "mixed",
            "settings": {"udp": true},
        }],
        "outbounds": [server.outbound],
    })
}

const BROKEN: &str = "This link is incomplete";

fn decoded(s: &str) -> String {
    percent_decode_str(s).decode_utf8_lossy().into_owned()
}

/// `vless://<id>@host:port?type=ws&security=tls…#name`, and trojan's with a password for the ID.
fn parse_url(link: &str, kind: &'static str) -> Result<Server, String> {
    let url = Url::parse(link).map_err(|_| BROKEN)?;
    let host = url.host_str().unwrap_or_default();
    let host = decoded(host.trim_start_matches('[').trim_end_matches(']'));
    let user = decoded(url.username());
    if host.is_empty() || user.is_empty() {
        return Err(BROKEN.into());
    }
    let port = url.port().unwrap_or(443);
    let p: HashMap<String, String> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.trim().to_string()))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    let get = |k: &str| p.get(k).cloned().unwrap_or_default();
    let settings = if kind == "vless" {
        let encryption = p.get("encryption").map_or("none", String::as_str);
        let mut s = json!({"address": host, "port": port, "id": user, "encryption": encryption});
        if let Some(flow) = p.get("flow") {
            s["flow"] = json!(flow);
        }
        s
    } else {
        json!({"address": host, "port": port, "password": user})
    };
    let security = match p.get("security") {
        Some(s) => s.to_ascii_lowercase(),
        None if kind == "trojan" => "tls".into(),
        None => "none".into(),
    };
    let stream = Stream {
        network: get("type"),
        security,
        host: get("host"),
        path: get("path"),
        header: get("headerType"),
        service: get("serviceName"),
        multi: get("mode") == "multi",
        p,
    };
    finish(
        kind,
        decoded(url.fragment().unwrap_or_default()),
        host,
        port,
        settings,
        stream,
    )
}

/// `vmess://` and base64 of a JSON object.
fn parse_vmess(link: &str) -> Result<Server, String> {
    let body = link.split_once("://").map_or("", |(_, b)| b);
    let v: Value = base64_text(body)
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or(BROKEN)?;
    // Numbers come as text from some apps.
    let get = |k: &str| match &v[k] {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let (host, id) = (get("add"), get("id"));
    let port: u16 = get("port").parse().map_err(|_| BROKEN)?;
    if host.is_empty() || id.is_empty() {
        return Err(BROKEN.into());
    }
    let cipher = Some(get("scy")).filter(|s| !s.is_empty());
    let settings = json!({
        "address": host, "port": port, "id": id,
        "security": cipher.unwrap_or_else(|| "auto".into()),
    });
    let p: HashMap<String, String> = ["sni", "alpn", "fp"]
        .iter()
        .map(|k| (k.to_string(), get(k)))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    let stream = Stream {
        network: get("net"),
        security: if get("tls").is_empty() {
            "none".into()
        } else {
            get("tls").to_ascii_lowercase()
        },
        host: get("host"),
        service: get("path"),
        path: get("path"),
        multi: get("type") == "multi",
        header: get("type"),
        p,
    };
    finish("vmess", get("ps"), host, port, settings, stream)
}

fn finish(
    kind: &'static str,
    name: String,
    host: String,
    port: u16,
    settings: Value,
    stream: Stream,
) -> Result<Server, String> {
    let address = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    Ok(Server {
        name: Some(name.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or(host),
        kind,
        address,
        outbound: json!({"protocol": kind, "settings": settings, "streamSettings": stream.build()?}),
    })
}

/// How the link says the server is reached.
struct Stream {
    network: String,
    security: String,
    host: String,
    path: String,
    header: String,
    service: String,
    multi: bool,
    /// The link's other parameters.
    p: HashMap<String, String>,
}

impl Stream {
    fn build(self) -> Result<Value, String> {
        let path = if self.path.is_empty() {
            "/"
        } else {
            &self.path
        };
        let network = self.network.to_ascii_lowercase();
        let (network, key, transport) = match network.as_str() {
            "" | "tcp" | "raw" => {
                let mut s = json!({});
                if self.header == "http" {
                    let mut request = json!({"path": path.split(',').collect::<Vec<_>>()});
                    if !self.host.is_empty() {
                        let hosts: Vec<&str> = self.host.split(',').collect();
                        request["headers"] = json!({"Host": hosts});
                    }
                    s["header"] = json!({"type": "http", "request": request});
                }
                ("raw", "rawSettings", s)
            }
            "ws" | "websocket" => ("ws", "wsSettings", json!({"path": path, "host": self.host})),
            "httpupgrade" => (
                "httpupgrade",
                "httpupgradeSettings",
                json!({"path": path, "host": self.host}),
            ),
            "xhttp" | "splithttp" => {
                let mut s = json!({"path": path, "host": self.host});
                if let Some(mode) = self.p.get("mode") {
                    s["mode"] = json!(mode);
                }
                if let Some(extra) = self.p.get("extra") {
                    s["extra"] = serde_json::from_str(extra).map_err(|_| BROKEN)?;
                }
                ("xhttp", "xhttpSettings", s)
            }
            "grpc" => (
                "grpc",
                "grpcSettings",
                json!({
                    "serviceName": self.service,
                    "authority": self.p.get("authority").cloned().unwrap_or_default(),
                    "multiMode": self.multi,
                }),
            ),
            other => return Err(format!("“{other}” connections aren't supported")),
        };
        let mut out = json!({"network": network, "security": self.security, key: transport});
        let mut sec = json!({});
        let mut take = |from: &str, to: &str| {
            if let Some(v) = self.p.get(from) {
                sec[to] = json!(v);
            }
        };
        take("sni", "serverName");
        take("fp", "fingerprint");
        match self.security.as_str() {
            "none" => {}
            "tls" => {
                // `allowInsecure` isn't taken over: Xray no longer connects without checking
                // the certificate.
                take("ech", "echConfigList");
                take("pcs", "pinnedPeerCertSha256");
                take("vcn", "verifyPeerCertByName");
                if let Some(alpn) = self.p.get("alpn") {
                    sec["alpn"] = json!(alpn.split(',').map(str::trim).collect::<Vec<_>>());
                }
                if !self.p.contains_key("sni") && !self.host.is_empty() {
                    sec["serverName"] = json!(self.host);
                }
                out["tlsSettings"] = sec;
            }
            "reality" => {
                take("pbk", "password");
                take("sid", "shortId");
                take("spx", "spiderX");
                take("pqv", "mldsa65Verify");
                if !self.p.contains_key("fp") {
                    sec["fingerprint"] = json!("chrome");
                }
                out["realitySettings"] = sec;
            }
            other => return Err(format!("“{other}” security isn't supported")),
        }
        Ok(out)
    }
}

/// Text in base64, in either alphabet, with or without padding and line breaks.
fn base64_text(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut bits, mut n) = (0u32, 0);
    for b in s.bytes().filter(|b| !b.is_ascii_whitespace()) {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    String::from_utf8(out).ok().filter(|t| !t.is_empty())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const ID: &str = "d342d11e-d424-4583-b36e-524ab1f0afa4";

    #[test]
    fn a_worker_link_as_edgetunnel_gives_it() {
        let link = format!(
            "vless://{ID}@edge.me.workers.dev:443?encryption=none&security=tls&sni=edge.me.workers.dev&fp=randomized&type=ws&host=edge.me.workers.dev&path=%2F%3Fed%3D2048#My%20Worker"
        );
        let s = parse(&link).unwrap();
        assert_eq!((s.name.as_str(), s.kind), ("My Worker", "vless"));
        assert_eq!(s.address, "edge.me.workers.dev:443");
        let host = "edge.me.workers.dev";
        assert_eq!(
            config(&s, 10818)["outbounds"][0],
            json!({
                "protocol": "vless",
                "settings": {"address": host, "port": 443, "id": ID, "encryption": "none"},
                "streamSettings": {
                    "network": "ws", "security": "tls",
                    "wsSettings": {"path": "/?ed=2048", "host": host},
                    "tlsSettings": {"serverName": host, "fingerprint": "randomized"},
                },
            })
        );
        assert_eq!(config(&s, 10818)["inbounds"][0]["listen"], "127.0.0.1");
    }

    #[test]
    fn reality_trojan_and_ipv6() {
        let s = parse(&format!(
            "vless://{ID}@[2001:db8::1]:8443?type=tcp&security=reality&pbk=KEY&sid=ab&sni=x.example&flow=xtls-rprx-vision"
        ))
        .unwrap();
        assert_eq!(s.address, "[2001:db8::1]:8443");
        assert_eq!(s.outbound["settings"]["address"], "2001:db8::1");
        assert_eq!(s.outbound["settings"]["flow"], "xtls-rprx-vision");
        assert_eq!(
            s.outbound["streamSettings"]["realitySettings"],
            json!({"serverName": "x.example", "fingerprint": "chrome", "password": "KEY", "shortId": "ab"})
        );
        // Trojan is TLS unless it says otherwise, and has no name here.
        let s = parse("trojan://p%40ss@t.example:443").unwrap();
        assert_eq!((s.name.as_str(), s.kind), ("t.example", "trojan"));
        assert_eq!(s.outbound["settings"]["password"], "p@ss");
        assert_eq!(s.outbound["streamSettings"]["security"], "tls");
    }

    #[test]
    fn vmess_and_subscriptions() {
        // {"v":"2","ps":"N","add":"1.2.3.4","port":"80","id":"abc","aid":"0","net":"ws","path":"/w","host":"h.example","tls":""}
        let link = "vmess://eyJ2IjoiMiIsInBzIjoiTiIsImFkZCI6IjEuMi4zLjQiLCJwb3J0IjoiODAiLCJpZCI6ImFiYyIsImFpZCI6IjAiLCJuZXQiOiJ3cyIsInBhdGgiOiIvdyIsImhvc3QiOiJoLmV4YW1wbGUiLCJ0bHMiOiIifQ==";
        let s = parse(link).unwrap();
        assert_eq!((s.name.as_str(), s.address.as_str()), ("N", "1.2.3.4:80"));
        assert_eq!(s.outbound["settings"]["security"], "auto");
        assert_eq!(
            s.outbound["streamSettings"],
            json!({"network": "ws", "security": "none", "wsSettings": {"path": "/w", "host": "h.example"}})
        );
        // "trojan://a@b:1\ntrojan://c@d:2"
        assert_eq!(
            links_in("dHJvamFuOi8vYUBiOjEKdHJvamFuOi8vY0BkOjI="),
            ["trojan://a@b:1", "trojan://c@d:2"]
        );
        assert_eq!(links_in(" trojan://a@b:1 \r\n\r\nnote").len(), 1);
        assert!(links_in("hello there").is_empty());
    }

    #[test]
    fn what_cannot_work_is_refused() {
        for bad in [
            "https://example.com",
            "vless://@host:443",
            "vless://id@host:443?type=quic",
            "vless://id@host:443?security=xtls",
            "vmess://nonsense",
            "",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}

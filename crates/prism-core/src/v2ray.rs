//! V2Ray servers (Settings › V2Ray): reading `vless://`, `vmess://`, `trojan://` and `wireguard://`
//! links and WireGuard's own configurations, and the configuration for the engine, Xray, that connects
//! to them. `manager::v2ray` installs and runs it.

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
    /// `vless`, `vmess`, `trojan` or `wireguard`; `http` or `socks` for a proxy.
    pub kind: &'static str,
    /// `host:port`
    pub address: String,
    /// Xray's description of the connection to it.
    outbound: Value,
}

/// The links in pasted text: one a line, or all of them in base64, as subscriptions give them.
/// WireGuard configurations become links; one that can't is given back for [`parse`] to say why.
pub fn links_in(text: &str) -> Vec<String> {
    let split = |t: &str| -> Vec<String> {
        t.split_whitespace()
            .filter(|l| l.contains("://"))
            .map(str::to_string)
            .collect()
    };
    // ASCII only, so that the positions stay the same.
    let lower = text.to_ascii_lowercase();
    let mut starts: Vec<usize> = lower.match_indices("[interface]").map(|(i, _)| i).collect();
    let mut found = split(&text[..starts.first().copied().unwrap_or(text.len())]);
    starts.push(text.len());
    for at in starts.windows(2) {
        let conf = &text[at[0]..at[1]];
        found.push(wireguard_link(conf).unwrap_or_else(|_| conf.to_string()));
    }
    if !found.is_empty() {
        return found;
    }
    base64_text(text).map(|t| split(&t)).unwrap_or_default()
}

pub fn parse(link: &str) -> Result<Server, String> {
    let link = link.trim();
    if link.starts_with('[') {
        return parse_wireguard(&wireguard_link(link)?);
    }
    match link.split_once("://").map(|(s, _)| s.to_ascii_lowercase()) {
        Some(s) if s == "vless" => parse_url(link, "vless"),
        Some(s) if s == "trojan" => parse_url(link, "trojan"),
        Some(s) if s == "vmess" => parse_vmess(link),
        Some(s) if s == "wireguard" => parse_wireguard(link),
        _ => Err("Only vless://, vmess://, trojan:// and wireguard:// links work".into()),
    }
}

/// The proxy from Settings › Proxy as a server: `http://`, `https://` or `socks5://`, with its user
/// name and password inside.
pub fn parse_proxy(link: &str) -> Result<Server, String> {
    const UNREADABLE: &str = "The proxy's address can't be read";
    let url = Url::parse(link.trim()).map_err(|_| UNREADABLE)?;
    let (kind, port) = match url.scheme() {
        "http" => ("http", 80),
        "https" => ("http", 443),
        "socks5" | "socks5h" => ("socks", 1080),
        other => return Err(format!("“{other}” proxies can't carry the whole device")),
    };
    let host = url.host_str().unwrap_or_default();
    let host = decoded(host.trim_start_matches('[').trim_end_matches(']'));
    if host.is_empty() {
        return Err(UNREADABLE.into());
    }
    let port = url.port().unwrap_or(port);
    let mut settings = json!({"address": host, "port": port});
    if !url.username().is_empty() {
        settings["user"] = json!(decoded(url.username()));
        settings["pass"] = json!(decoded(url.password().unwrap_or_default()));
    }
    let mut outbound = json!({"protocol": kind, "settings": settings});
    if url.scheme() == "https" {
        outbound["streamSettings"] = json!({
            "network": "raw", "security": "tls", "tlsSettings": {"serverName": host},
        });
    }
    Ok(Server {
        name: host.clone(),
        kind,
        address: address(&host, port),
        outbound,
    })
}

/// A server's link or a proxy's address: what the tunnel's helper gets.
pub fn parse_any(link: &str) -> Result<Server, String> {
    match link.trim().split_once("://").map(|(s, _)| s) {
        Some("http" | "https" | "socks5" | "socks5h") => parse_proxy(link),
        _ => parse(link),
    }
}

/// Whether the proxy at `address` (`host:port`) is a program on this computer. The tunnel would
/// send that program's own connection back to it.
pub fn is_this_computer(address: &str) -> bool {
    let host = address.rsplit_once(':').map_or(address, |(h, _)| h);
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}

fn address(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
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

/// The files of the engine's Windows release that run as administrator, and their SHA-256. They
/// change with [`ENGINE_VERSION`]: `real_engine` says which ones they should be.
pub const TUNNEL_FILES: &[(&str, &str)] = &[
    (
        "wintun.dll",
        "e5da8447dc2c320edc0fc52fa01885c103de8c118481f683643cacc3220dafce",
    ),
    (
        "xray.exe",
        "ae822a90c80378365c4656b6606b3f226d36aa7cd4c1255c37fb8f031fcab3eb",
    ),
];

/// The adapter's own address: what goes into the tunnel leaves from it.
pub const TUNNEL_ADDRESS: std::net::Ipv4Addr = std::net::Ipv4Addr::new(172, 19, 0, 1);

/// Cloudflare's network (cloudflare.com/ips-v4, and its resolver), and Claude's own addresses, which
/// are on it too: Workers can't connect to them. Other companies' own ones are found out by the
/// engine's `tunnel.rs`.
const CLOUDFLARE: &[&str] = &[
    "1.0.0.1/32",
    "1.1.1.1/32",
    "103.21.244.0/22",
    "103.22.200.0/22",
    "103.31.4.0/22",
    "104.16.0.0/13",
    "104.24.0.0/14",
    "108.162.192.0/18",
    "131.0.72.0/22",
    "141.101.64.0/18",
    "160.79.104.0/23",
    "162.158.0.0/15",
    "172.64.0.0/13",
    "173.245.48.0/20",
    "188.114.96.0/20",
    "190.93.240.0/20",
    "197.234.240.0/22",
    "198.41.128.0/17",
];

/// What happens to sites on Cloudflare's network when the tunnel leads to a Worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OnCloudflare {
    Direct,
    Block,
}

/// Addresses of home networks: they keep connecting directly.
pub(crate) const PRIVATE: &[&str] = &[
    "10.0.0.0/8",
    "100.64.0.0/10",
    "169.254.0.0/16",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "224.0.0.0/4",
    "255.255.255.255/32",
];

/// [`config`] plus a network adapter that takes in the whole computer's traffic. `own` are the
/// programs that connect directly from it, `direct` the sites, written like `Proxy::bypass`.
///
/// Only IPv4 goes in, and IPv6 is blocked: many servers can't reach it, and it would go around the
/// tunnel. Names are looked up through the server, at Google, because a Worker can't
/// connect to Cloudflare's own resolver. QUIC is refused, so that browsers use TCP: a Worker
/// carries no UDP but DNS. WireGuard carries it all. `cloudflare` is for our own Worker relay.
///
/// On `stats`, a port of this computer, the engine says how much it carried: `device` through the
/// server, `around` directly, without the home network and `own`.
pub fn tunnel_config(
    server: &Server,
    port: u16,
    direct: &[String],
    own: &[String],
    cloudflare: Option<OnCloudflare>,
    stats: u16,
) -> Value {
    let mut c = config(server, port);
    if cfg!(test) {
        // `real_tunnel` prints which way each connection took.
        c["log"]["loglevel"] = json!("info");
    }
    c["stats"] = json!({});
    c["metrics"] = json!({"tag": "metrics", "listen": format!("127.0.0.1:{stats}")});
    c["policy"] = json!({"system": {"statsOutboundUplink": true, "statsOutboundDownlink": true}});
    c["dns"] = json!({"servers": ["https://8.8.8.8/dns-query"], "queryStrategy": "UseIPv4"});
    c["inbounds"].as_array_mut().expect("a list").insert(
        0,
        json!({
            "tag": "tun",
            "port": 0,
            "protocol": "tun",
            "settings": {
                "name": "Prism Relay",
                "desc": "Prism Relay",
                "mtu": 1500,
                "gateway": [format!("{TUNNEL_ADDRESS}/30")],
                "dns": ["8.8.8.8"],
                "autoSystemRoutingTable": ["0.0.0.0/0"],
                "autoOutboundsInterface": "auto",
                "autoSystemWfpBlockLeak": ["dns", "misconfigtun"],
            },
            // The names are for the excluded sites only.
            "sniffing": {"enabled": true, "destOverride": ["http", "tls"], "routeOnly": true},
        }),
    );
    // The first one is for everything no rule names. The computer's traffic has a second one to
    // the same server, to be counted apart from what comes in at the port.
    let wireguard = server.kind == "wireguard";
    let mut device = if wireguard {
        // A WireGuard key is good for one connection: two of them cut each other off. So this one
        // leads to the port, and shares the connection behind it.
        json!({"protocol": "socks", "settings": {"address": "127.0.0.1", "port": port}})
    } else {
        server.outbound.clone()
    };
    device["tag"] = json!("device");
    c["outbounds"].as_array_mut().expect("a list").extend([
        device,
        json!({"tag": "around", "protocol": "freedom"}),
        json!({"tag": "direct", "protocol": "freedom"}),
        json!({"tag": "block", "protocol": "blackhole"}),
        json!({"tag": "dns", "protocol": "dns"}),
    ]);
    let (ips, sites) = excluded(direct);
    let mut rules = vec![
        json!({"inboundTag": ["tun"], "port": "53", "outboundTag": "dns"}),
        json!({"inboundTag": ["tun"], "ip": PRIVATE, "outboundTag": "direct"}),
    ];
    if !own.is_empty() {
        rules.push(json!({"inboundTag": ["tun"], "process": own, "outboundTag": "direct"}));
    }
    if !ips.is_empty() {
        rules.push(json!({"inboundTag": ["tun"], "ip": ips, "outboundTag": "around"}));
    }
    if !sites.is_empty() {
        rules.push(json!({"inboundTag": ["tun"], "domain": sites, "outboundTag": "around"}));
    }
    if !wireguard {
        rules.push(json!({
            "inboundTag": ["tun"], "network": "udp", "port": "443", "outboundTag": "block",
        }));
    }
    if let Some(way) = cloudflare {
        let to = match way {
            OnCloudflare::Direct => "around",
            OnCloudflare::Block => "block",
        };
        rules.push(json!({"inboundTag": ["tun"], "ip": CLOUDFLARE, "outboundTag": to}));
    }
    rules.push(json!({"inboundTag": ["tun"], "outboundTag": "device"}));
    c["routing"] = json!({"rules": rules});
    c
}

/// Excluded sites as the engine writes them: addresses, and names with their subdomains.
fn excluded(direct: &[String]) -> (Vec<String>, Vec<String>) {
    let (mut ips, mut sites) = (Vec::new(), Vec::new());
    for entry in direct {
        let entry = entry.trim().to_ascii_lowercase();
        // A pasted link counts by its host.
        let entry = match entry.split_once("://") {
            Some((_, rest)) => rest.split(['/', ':', '?']).next().unwrap_or_default(),
            None => &entry,
        };
        let name = entry.trim_start_matches("*.").trim_start_matches('.');
        if name.parse::<std::net::IpAddr>().is_ok() {
            ips.push(name.to_string());
        } else if name.contains('*') {
            // `10.*` and the like
            let pattern = name.replace('.', "\\.").replace('*', ".*");
            sites.push(format!("regexp:^{pattern}$"));
        } else if !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
        {
            sites.push(format!("domain:{name}"));
        }
    }
    (ips, sites)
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

const WIREGUARD: &str = "This WireGuard configuration";

/// WireGuard's own configuration (`[Interface]` and `[Peer]`) as the link other apps make of it.
fn wireguard_link(conf: &str) -> Result<String, String> {
    let mut peers = 0;
    let mut interface: HashMap<String, String> = HashMap::new();
    let mut peer: HashMap<String, String> = HashMap::new();
    for line in conf.lines() {
        let line = line.split(['#', ';']).next().unwrap_or_default().trim();
        if line.starts_with('[') {
            if line.eq_ignore_ascii_case("[peer]") {
                peers += 1;
            }
        } else if let Some((k, v)) = line.split_once('=') {
            let part = if peers == 0 {
                &mut interface
            } else {
                &mut peer
            };
            // `Address`, `DNS` and `AllowedIPs` may come more than once.
            let all = part.entry(k.trim().to_ascii_lowercase()).or_default();
            if !all.is_empty() {
                all.push(',');
            }
            all.push_str(v.trim());
        }
    }
    match peers {
        0 => return Err(format!("{WIREGUARD} has no [Peer]")),
        1 => {}
        _ => return Err("WireGuard configurations with several peers aren't supported".into()),
    }
    // AmneziaWG: a server that expects these understands nothing else.
    let other = |k: &str, usual: &str| interface.get(k).is_some_and(|v| v != usual);
    if ["s1", "s2", "s3", "s4"].iter().any(|k| other(k, "0"))
        || [("h1", "1"), ("h2", "2"), ("h3", "3"), ("h4", "4")]
            .iter()
            .any(|(k, usual)| other(k, usual))
    {
        return Err("AmneziaWG servers aren't supported, only plain WireGuard".into());
    }
    let endpoint = peer
        .get("endpoint")
        .ok_or(format!("{WIREGUARD} has no Endpoint"))?;
    let mut url = Url::parse(&format!("wireguard://{endpoint}"))
        .map_err(|_| format!("{WIREGUARD}'s Endpoint can't be read"))?;
    let key = interface
        .get("privatekey")
        .ok_or(format!("{WIREGUARD} has no PrivateKey"))?;
    url.set_username(key)
        .map_err(|()| format!("{WIREGUARD}'s Endpoint can't be read"))?;
    {
        let mut q = url.query_pairs_mut();
        for (part, from, to) in [
            (&peer, "publickey", "publickey"),
            (&peer, "presharedkey", "presharedkey"),
            (&interface, "address", "address"),
            (&interface, "dns", "dns"),
            (&interface, "mtu", "mtu"),
            (&interface, "reserved", "reserved"),
            (&peer, "reserved", "reserved"),
            (&peer, "allowedips", "allowedips"),
            (&peer, "persistentkeepalive", "keepalive"),
        ] {
            if let Some(v) = part.get(from).filter(|v| !v.is_empty()) {
                q.append_pair(to, v);
            }
        }
    }
    Ok(url.into())
}

/// `wireguard://<private key>@host:port?publickey=…&address=…&reserved=1,2,3&mtu=1280#name`
fn parse_wireguard(link: &str) -> Result<Server, String> {
    let url = Url::parse(link).map_err(|_| BROKEN)?;
    let host = url.host_str().unwrap_or_default();
    let host = decoded(host.trim_start_matches('[').trim_end_matches(']'));
    if host.is_empty() {
        return Err(BROKEN.into());
    }
    let p: HashMap<String, String> = url
        .query_pairs()
        .map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_string()))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    let list = |k: &str| -> Vec<&str> {
        let all = p.get(k).map_or("", String::as_str).split(',');
        all.map(str::trim).filter(|v| !v.is_empty()).collect()
    };
    // Some apps leave the `+` of base64 as it is, which reads as a space.
    let key = |v: &str, what: &str| {
        let v = v.trim().replace(' ', "+");
        match base64_bytes(&v) {
            Some(k) if k.len() == 32 => Ok(v),
            _ => Err(format!("{WIREGUARD}'s {what} is missing or incomplete")),
        }
    };
    let secret = key(&decoded(url.username()), "private key")?;
    let public = p.get("publickey").map_or("", String::as_str);
    let address = address(&host, url.port().unwrap_or(51820));
    let mut peer = json!({"publicKey": key(public, "public key")?, "endpoint": address});
    if let Some(shared) = p.get("presharedkey") {
        peer["preSharedKey"] = json!(key(shared, "preshared key")?);
    }
    let is_range = |v: &&str| {
        let ip = v.split_once('/').map_or(*v, |(ip, _)| ip);
        ip.parse::<std::net::IpAddr>().is_ok()
    };
    let own = list("address");
    if own.is_empty() || !own.iter().all(is_range) {
        return Err(format!("{WIREGUARD}'s Address is missing or can't be read"));
    }
    let allowed = list("allowedips");
    if !allowed.iter().all(is_range) {
        return Err(format!("{WIREGUARD}'s AllowedIPs can't be read"));
    }
    if !allowed.is_empty() {
        peer["allowedIPs"] = json!(allowed);
    }
    let number = |k: &str| -> Result<Option<u16>, String> {
        let v = p.get(k).filter(|v| *v != "off");
        v.map(|v| {
            v.parse()
                .map_err(|_| format!("{WIREGUARD}'s {k} can't be read"))
        })
        .transpose()
    };
    if let Some(secs) = number("keepalive")? {
        peer["keepAlive"] = json!(secs);
    }
    let mut settings = json!({
        "secretKey": secret,
        "address": own,
        "peers": [peer],
        "mtu": number("mtu")?.filter(|n| *n != 0).unwrap_or(1420),
        // Its own network stack everywhere, as on Windows.
        "noKernelTun": true,
    });
    // `DNS` may name search domains too.
    let mut dns = list("dns");
    dns.retain(|v| v.parse::<std::net::IpAddr>().is_ok());
    if !dns.is_empty() {
        settings["remoteDNS"] = json!(dns);
    }
    if let Some(v) = p.get("reserved") {
        settings["reserved"] = json!(reserved(v).ok_or(format!(
            "{WIREGUARD}'s Reserved isn't three numbers up to 255"
        ))?);
    }
    let name = decoded(url.fragment().unwrap_or_default());
    let name = match name.trim() {
        "" if is_warp(&address) => "Cloudflare WARP".to_string(),
        "" => host,
        name => name.to_string(),
    };
    Ok(Server {
        name,
        kind: "wireguard",
        address,
        outbound: json!({"protocol": "wireguard", "settings": settings}),
    })
}

/// Cloudflare WARP's three bytes: `1, 2, 3`, `[1, 2, 3]`, or in base64.
fn reserved(v: &str) -> Option<[u8; 3]> {
    let bytes = if v.contains(',') {
        let v = v.trim_start_matches('[').trim_end_matches(']');
        let bytes: Result<Vec<u8>, _> = v.split(',').map(|n| n.trim().parse()).collect();
        bytes.ok()?
    } else {
        base64_bytes(&v.replace(' ', "+"))?
    };
    bytes.try_into().ok()
}

/// Whether the server at `address` (`host:port`) is Cloudflare WARP's.
pub fn is_warp(address: &str) -> bool {
    let host = address.rsplit_once(':').map_or(address, |(h, _)| h);
    host.to_ascii_lowercase().ends_with(".cloudflareclient.com")
}

/// The host in a WireGuard server's link. The engine would pick one of its addresses at random, also
/// an IPv6 one that can't be reached, and with the whole device look it up through the very tunnel
/// that leads there.
pub fn wireguard_host(link: &str) -> Option<String> {
    let url = Url::parse(link.trim()).ok()?;
    let host = url.host_str().filter(|_| url.scheme() == "wireguard")?;
    Some(decoded(host))
}

/// The same link with the host's address in its place.
pub fn wireguard_at(link: &str, ip: std::net::IpAddr) -> Option<String> {
    let mut url = Url::parse(link.trim()).ok()?;
    let host = match ip {
        std::net::IpAddr::V4(ip) => ip.to_string(),
        std::net::IpAddr::V6(ip) => format!("[{ip}]"),
    };
    url.set_host(Some(&host)).ok()?;
    Some(url.into())
}

fn finish(
    kind: &'static str,
    name: String,
    host: String,
    port: u16,
    settings: Value,
    stream: Stream,
) -> Result<Server, String> {
    let address = address(&host, port);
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

fn base64_text(s: &str) -> Option<String> {
    let text = String::from_utf8(base64_bytes(s)?).ok()?;
    Some(text).filter(|t| !t.is_empty())
}

/// What base64 says, in either alphabet, with or without padding and line breaks.
fn base64_bytes(s: &str) -> Option<Vec<u8>> {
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
    Some(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const ID: &str = "d342d11e-d424-4583-b36e-524ab1f0afa4";

    #[test]
    fn the_tunnel_leaves_out_the_home_network_excluded_sites_and_the_app() {
        let s = parse("trojan://p@a.example:443").unwrap();
        let direct = ["*.Bank.example", "203.0.113.7", "shop.*", "<local>", ""].map(String::from);
        let c = tunnel_config(&s, 10818, &direct, &["prism-relay.exe".into()], None, 10819);
        assert_eq!(c["inbounds"][0]["protocol"], "tun");
        assert_eq!(c["inbounds"][1]["port"], 10818);
        // What no rule names goes to the first one, the computer's traffic to its like.
        assert_eq!(c["outbounds"][0]["protocol"], "trojan");
        assert_eq!(c["outbounds"][1]["protocol"], "trojan");
        assert_eq!(c["outbounds"][1]["tag"], "device");
        assert_eq!(c["metrics"]["listen"], "127.0.0.1:10819");
        let rules = c["routing"]["rules"].as_array().unwrap();
        // Its own proxy port is left to the server.
        assert!(rules.iter().all(|r| r["inboundTag"] == json!(["tun"])));
        assert_eq!(rules[0]["outboundTag"], "dns");
        let near = rules[1]["ip"].as_array().unwrap();
        assert!(near.contains(&json!("192.168.0.0/16")));
        assert_eq!(rules[2]["process"], json!(["prism-relay.exe"]));
        assert_eq!(rules[3]["ip"], json!(["203.0.113.7"]));
        assert_eq!(
            rules[4]["domain"],
            json!(["domain:bank.example", r"regexp:^shop\..*$"])
        );
        assert_eq!(rules[5]["outboundTag"], "block");
        assert_eq!(rules[6]["outboundTag"], "device");
        assert_eq!(rules.len(), 7);
    }

    #[test]
    fn a_proxy_carries_the_whole_device() {
        let s = parse_any("socks5h://us%40er:p%3Aw@proxy.example:1081").unwrap();
        assert_eq!(
            (s.kind, s.address.as_str()),
            ("socks", "proxy.example:1081")
        );
        assert_eq!(
            s.outbound,
            json!({"protocol": "socks", "settings": {
                "address": "proxy.example", "port": 1081, "user": "us@er", "pass": "p:w",
            }})
        );
        let s = parse_any("https://proxy.example").unwrap();
        assert_eq!((s.kind, s.address.as_str()), ("http", "proxy.example:443"));
        assert_eq!(s.outbound["streamSettings"]["security"], "tls");
        assert!(s.outbound["settings"].get("user").is_none());
        assert_eq!(parse_any("http://10.0.0.2").unwrap().address, "10.0.0.2:80");
        assert!(parse_any("socks4://proxy.example:1080").is_err());
        // Only links count as servers.
        assert!(parse("socks5://proxy.example:1080").is_err());
        for here in ["127.0.0.1:8080", "localhost:1080", "[::1]:1080"] {
            assert!(is_this_computer(here), "{here}");
        }
        assert!(!is_this_computer("proxy.example:1080"));
    }

    #[test]
    fn sites_a_worker_cannot_reach_go_around_it_or_nowhere() {
        let s = parse_any("socks5://127.0.0.1:5000").unwrap();
        let direct = ["https://Shop.example/a?b".to_string()];
        for (way, tag) in [
            (OnCloudflare::Direct, "around"),
            (OnCloudflare::Block, "block"),
        ] {
            let c = tunnel_config(&s, 10818, &direct, &[], Some(way), 10819);
            let rules = c["routing"]["rules"].as_array().unwrap();
            assert_eq!(rules[2]["domain"], json!(["domain:shop.example"]));
            let last = &rules[rules.len() - 2];
            assert!(
                last["ip"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("104.16.0.0/13"))
            );
            assert_eq!(last["outboundTag"], tag);
        }
    }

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

    /// Made up for the tests: the client's private key, and the server's public one.
    const SECRET: &str = "YBhideRheejlaHjbfe//A01tyTs1lnHKF5BWH2+4CUU=";
    const PUBLIC: &str = "0lfTSF+pRYiDIT/ytlwsGpS9y6Z/X35pZHM2QMX91Aw=";

    fn warp() -> String {
        format!(
            "[Interface]\r\nPrivateKey = {SECRET}\r\nAddress = 172.16.0.2/32\r\nAddress = 2606:4700:110::2/128\r\n\
             DNS = 1.1.1.1, home.example\r\nMTU = 1280\r\nReserved = 240, 25, 146 # mine\r\n\r\n\
             [Peer]\r\nPublicKey = {PUBLIC}\r\nAllowedIPs = 0.0.0.0/0, ::/0\r\n\
             Endpoint = engage.cloudflareclient.com:2408\r\n"
        )
    }

    #[test]
    fn a_wireguard_configuration_becomes_a_link() {
        let links = links_in(&format!("trojan://a@b:1\n{}{}", warp(), warp()));
        assert_eq!(links.len(), 3);
        assert_eq!(links[1], links[2]);
        let s = parse(&links[1]).unwrap();
        assert_eq!((s.name.as_str(), s.kind), ("Cloudflare WARP", "wireguard"));
        assert_eq!(s.address, "engage.cloudflareclient.com:2408");
        assert_eq!(
            s.outbound["settings"],
            json!({
                "secretKey": SECRET,
                "address": ["172.16.0.2/32", "2606:4700:110::2/128"],
                "peers": [{
                    "publicKey": PUBLIC, "endpoint": "engage.cloudflareclient.com:2408",
                    "allowedIPs": ["0.0.0.0/0", "::/0"],
                }],
                "mtu": 1280, "noKernelTun": true, "remoteDNS": ["1.1.1.1"],
                "reserved": [240, 25, 146],
            })
        );
        assert_eq!(parse(&warp()).unwrap(), s);

        // Before the whole device goes through it, its host is looked up.
        let host = wireguard_host(&links[1]).unwrap();
        assert_eq!(host, "engage.cloudflareclient.com");
        for (ip, at) in [
            ("162.159.192.1", "162.159.192.1:2408"),
            ("2001:db8::1", "[2001:db8::1]:2408"),
        ] {
            let there = parse(&wireguard_at(&links[1], ip.parse().unwrap()).unwrap()).unwrap();
            assert_eq!(there.address, at);
            assert_eq!(there.outbound["settings"]["secretKey"], SECRET);
        }
        assert!(wireguard_host("trojan://a@b:1").is_none());
    }

    #[test]
    fn wireguard_links_of_other_apps() {
        // The public key's `+` and `/` left as they are, and the reserved bytes in base64.
        let link = format!(
            "wireguard://{}@[2001:db8::1]?PublicKey={PUBLIC}&address=10.0.0.2&reserved=8BmS&keepalive=25#Home",
            SECRET.replace('/', "%2F").replace('=', "%3D")
        );
        let s = parse(&link).unwrap();
        assert_eq!(
            (s.name.as_str(), s.address.as_str()),
            ("Home", "[2001:db8::1]:51820")
        );
        let settings = &s.outbound["settings"];
        assert_eq!(settings["secretKey"], SECRET);
        assert_eq!(settings["peers"][0]["publicKey"], PUBLIC);
        assert_eq!(settings["peers"][0]["keepAlive"], 25);
        assert_eq!(settings["reserved"], json!([240, 25, 146]));
        assert_eq!(settings["mtu"], 1420);
    }

    #[test]
    fn wireguard_that_cannot_work_says_why() {
        for (from, to, why) in [
            ("[Peer]", "[Other]", "no [Peer]"),
            ("[Peer]", "[Peer]\n[Peer]", "several peers"),
            ("Endpoint", "End", "no Endpoint"),
            ("PrivateKey", "Key", "no PrivateKey"),
            (SECRET, "c2hvcnQ=", "private key"),
            (PUBLIC, "", "public key"),
            ("Address", "Adr", "Address"),
            ("240, 25, 146", "1, 2, 256", "Reserved"),
            ("::/0", "all", "AllowedIPs"),
            ("MTU = 1280", "H1 = 77", "AmneziaWG"),
        ] {
            let conf = warp().replace(from, to);
            let links = links_in(&conf);
            assert_eq!(links.len(), 1);
            let e = parse(&links[0]).unwrap_err();
            assert!(e.contains(why), "{from}: {e}");
            assert!(!e.contains(SECRET));
        }
    }

    #[test]
    fn the_whole_device_shares_the_one_wireguard_connection() {
        let s = parse(&warp()).unwrap();
        let c = tunnel_config(&s, 10818, &[], &[], None, 10819);
        let out = c["outbounds"].as_array().unwrap();
        assert_eq!(
            out.iter().filter(|o| o["protocol"] == "wireguard").count(),
            1
        );
        // What comes in at the port has no rule, so it takes the first one.
        assert_eq!(out[0]["protocol"], "wireguard");
        assert_eq!(
            out[1],
            json!({"tag": "device", "protocol": "socks", "settings": {"address": "127.0.0.1", "port": 10818}})
        );
        // QUIC goes through.
        let rules = c["routing"]["rules"].as_array().unwrap();
        assert!(rules.iter().all(|r| r["outboundTag"] != "block"));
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

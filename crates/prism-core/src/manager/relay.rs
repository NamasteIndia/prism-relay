//! Whether the Cloudflare Worker relay answers, and how fast: for the status bar, Settings ›
//! Proxy and the extension's popup.
//!
//! Looked up only while somebody watches: asking for the status starts a new look when the last
//! one is older than [`FRESH`]. The Worker is asked for nothing (its key, but no link), which any
//! version of it answers with "missing or invalid ?url=" when the key is right.
//!
//! Torrents and downloads through the relay can fill the connection so that this question isn't
//! answered in time. As long as their bytes come from the Worker it does work: it is `busy`.

use super::{Core, jobs};
use crate::model::now_ms;
use crate::settings::{RelayRegion, Settings};
use futures_util::StreamExt;
use prism_engine::{ProxyConfig, RelayConfig};
use reqwest::header::HeaderMap;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};
use url::Url;

const FRESH: Duration = Duration::from_secs(10);
/// The connection to the Worker is kept open this long; on a new one, the first answer also
/// carries the time to open it.
const KEPT_OPEN: Duration = Duration::from_secs(60);
/// Where files come from through the Worker, and Cloudflare's own status, change rarely.
const REST_EVERY: Duration = Duration::from_secs(10 * 60);
const TIMEOUT: Duration = Duration::from_secs(8);
/// A look that failed counts as busy if the Worker sent something else this shortly before.
const HEARD_LATELY: Duration = Duration::from_secs(10);
const PINGS_KEPT: usize = 30;

/// The caller's address and country, from outside Cloudflare. It goes by the connection; others
/// (checkip.amazonaws.com) believe the headers Cloudflare adds, which name the same address for every Worker.
const WHERE_AM_I: &str = "https://ipinfo.io/json";
/// The same over the torrents' tunnel, which is plain TCP.
const WHERE_AM_I_HTTP: &str = "http://ipinfo.io/json";
/// Cloudflare's own page about the visitor, when the Worker may not fetch the other one.
const TRACE: &str = "https://www.cloudflare.com/cdn-cgi/trace";
const CLOUDFLARE_STATUS: &str = "https://www.cloudflarestatus.com/api/v2/status.json";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RelayState {
    /// Switched off, or without an address.
    #[default]
    Off,
    /// Not known yet.
    Checking,
    Ok,
    /// The Worker refuses the key.
    Key,
    /// Something answers, but not as the Worker should.
    Error,
    /// No answer.
    Unreachable,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayStatus {
    pub state: RelayState,
    /// The Worker's name, without the rest of its address.
    pub host: Option<String>,
    pub ping_ms: Option<u32>,
    /// It works, but the connection is too full for an answer in time: no ping.
    pub busy: bool,
    /// The latest pings, oldest first.
    pub pings: VecDeque<u32>,
    /// The Worker's address as this computer reaches it (not known behind a proxy).
    pub ip: Option<String>,
    /// The address the sites see when the Worker fetches a file.
    pub exit_ip: Option<String>,
    /// The country of that address.
    pub exit_country: Option<String>,
    /// The same for torrent peers, while torrents go through the Worker.
    pub peer_ip: Option<String>,
    pub peer_country: Option<String>,
    /// The Cloudflare data centre that answers: its airport code, city and country.
    pub colo: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    /// Cloudflare's status worldwide: `none` (no problems), `minor`, `major`, `critical`.
    pub cloudflare: Option<String>,
    /// ms since 1970.
    pub checked_at: Option<i64>,
    pub error: Option<String>,
}

/// The last look and what is needed for the next one.
#[derive(Default)]
pub struct Watch {
    /// What the status belongs to: other settings start over.
    settings: String,
    status: RelayStatus,
    looking: bool,
    looked: Option<Instant>,
    looked_rest: Option<Instant>,
    client: Option<reqwest::Client>,
}

/// One region's Worker, for the list in Settings › Proxy.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionPing {
    pub id: String,
    pub state: RelayState,
    pub ping_ms: Option<u32>,
}

/// Regions asked at the same time: more would only slow each other's answers.
const REGIONS_AT_ONCE: usize = 8;

/// The connections of the regions' pings, kept while the list is open.
#[derive(Default)]
pub struct RegionPings {
    settings: String,
    client: Option<reqwest::Client>,
    asked: HashMap<String, Instant>,
}

/// What a look at the Worker found.
struct Look {
    state: RelayState,
    ping_ms: Option<u32>,
    busy: bool,
    ip: Option<String>,
    colo: Option<String>,
    error: Option<String>,
}

impl Core {
    /// The relay as last seen. Starts another look when that is a while ago.
    pub fn relay_status(&self) -> RelayStatus {
        let s = self.settings();
        // V2Ray may have taken over all that went through it.
        let used = jobs::file_relay(&s).or_else(|| jobs::torrent_relay(&s));
        let Some(cfg) = used else {
            *self.0.relay.lock() = Watch::default();
            return RelayStatus::default();
        };
        // Compared only, never shown: it holds the key.
        let settings = format!(
            "{}\n{}\n{}\n{:?}\n{:?}",
            cfg.url,
            cfg.key,
            s.proxy.relay_torrents,
            jobs::own_proxy(&s),
            s.proxy.bypass
        );
        let mut w = self.0.relay.lock();
        if w.settings != settings {
            *w = Watch {
                settings: settings.clone(),
                status: RelayStatus {
                    state: RelayState::Checking,
                    host: Url::parse(&cfg.url)
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_string)),
                    ..Default::default()
                },
                ..Default::default()
            };
        }
        if !w.looking && w.looked.is_none_or(|t| t.elapsed() >= FRESH) {
            w.looking = true;
            let _rt = crate::rt::enter();
            let core = self.clone();
            tokio::spawn(async move { core.look_at_relay(cfg, s, settings).await });
        }
        w.status.clone()
    }

    /// How long each region's Worker takes to answer, from this computer on the connection it uses
    /// now. The Worker runs in its region, so the way there and back is in the time. Asked only
    /// while Settings › Proxy shows the list.
    pub async fn relay_region_pings(&self, regions: Vec<RelayRegion>) -> Vec<RegionPing> {
        let s = self.settings();
        let settings = format!("{:?}\n{:?}", jobs::own_proxy(&s), s.proxy.bypass);
        let cfg_of = |r: &RelayRegion| RelayConfig {
            url: r.url.trim().to_string(),
            key: s.proxy.relay_key.clone(),
            exclude: Vec::new(),
            strict: false,
        };
        // Only over HTTPS: the key goes along.
        let regions: Vec<_> = regions
            .into_iter()
            .filter(|r| r.url.trim().starts_with("https://"))
            .collect();
        let Some(first) = regions.first() else {
            return Vec::new();
        };
        let (client, asked) = {
            let mut p = self.0.relay_pings.lock();
            if p.settings != settings {
                *p = RegionPings {
                    settings,
                    ..Default::default()
                };
            }
            if p.client.is_none() {
                p.client = client_for(&cfg_of(first), &s).ok();
            }
            (p.client.clone(), p.asked.clone())
        };
        let Some(client) = client else {
            return Vec::new();
        };
        let found: Vec<_> = futures_util::stream::iter(regions.into_iter().map(|r| {
            let (client, cfg) = (client.clone(), cfg_of(&r));
            let warm = asked.get(&cfg.url).is_some_and(|t| t.elapsed() < KEPT_OPEN);
            async move {
                let l = look(&client, &cfg, warm).await;
                let ping_ms = l.ping_ms.filter(|_| l.state == RelayState::Ok);
                (
                    cfg.url,
                    RegionPing {
                        id: r.id,
                        state: l.state,
                        ping_ms,
                    },
                )
            }
        }))
        .buffer_unordered(REGIONS_AT_ONCE)
        .collect()
        .await;
        let ok = found.iter().filter(|f| f.1.state == RelayState::Ok);
        tracing::info!(
            "connection: asked the relay's Workers in {} regions for their ping, {} answered",
            found.len(),
            ok.count()
        );
        let mut p = self.0.relay_pings.lock();
        let now = Instant::now();
        found
            .into_iter()
            .map(|(url, ping)| {
                if ping.state == RelayState::Unreachable {
                    p.asked.remove(&url);
                } else {
                    p.asked.insert(url, now);
                }
                ping
            })
            .collect()
    }

    async fn look_at_relay(&self, cfg: RelayConfig, s: Settings, settings: String) {
        let (client, warm, rest_due) = {
            let w = self.0.relay.lock();
            (
                w.client.clone(),
                w.looked.is_some_and(|t| t.elapsed() < KEPT_OPEN),
                w.looked_rest.is_none_or(|t| t.elapsed() >= REST_EVERY),
            )
        };
        let warm = warm && client.is_some();
        let client = client.map_or_else(|| client_for(&cfg, &s), Ok);
        let host = Url::parse(cfg.url.trim())
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        // Listens from now on, so that the end of this look knows what came meanwhile.
        prism_engine::relay_heard(&host);
        let look = match &client {
            Ok(c) => look(c, &cfg, warm).await,
            Err(e) => failed(RelayState::Error, e.clone()),
        };
        let look = or_busy(look, prism_engine::relay_heard(&host));
        let ok = look.state == RelayState::Ok;
        {
            let mut w = self.0.relay.lock();
            // The settings changed meanwhile: this was about the ones before.
            if w.settings != settings {
                return;
            }
            if w.status.state != look.state || w.status.busy != look.busy {
                tracing::info!(
                    "connection: relay check at {}: {:?}{}{}",
                    w.status.host.as_deref().unwrap_or("?"),
                    look.state,
                    if look.busy {
                        " (busy: no answer in time, but downloads or torrents get data from it)"
                    } else {
                        ""
                    },
                    look.error
                        .as_deref()
                        .map(|e| format!(" ({e})"))
                        .unwrap_or_default()
                );
            }
            w.client = client.clone().ok();
            w.looked = Some(Instant::now());
            w.looking = false;
            let place = look.colo.as_deref().and_then(place_of);
            let st = &mut w.status;
            st.state = look.state;
            st.ping_ms = look.ping_ms;
            st.busy = look.busy;
            if let Some(ms) = look.ping_ms {
                if st.pings.len() >= PINGS_KEPT {
                    st.pings.pop_front();
                }
                st.pings.push_back(ms);
            }
            st.error = look.error;
            st.checked_at = Some(now_ms());
            if look.ip.is_some() {
                st.ip = look.ip;
            }
            if look.colo.is_some() {
                st.colo = look.colo;
                st.city = place.map(|p| p.0.to_string());
                if let Some((_, country)) = place {
                    st.country = Some(country.to_string());
                }
            }
            if !rest_due {
                return;
            }
            w.looked_rest = Some(Instant::now());
        }
        let Ok(client) = client else { return };
        let trace = async {
            if ok {
                exit_of(&client, &cfg).await
            } else {
                None
            }
        };
        let peers = async {
            match jobs::torrent_relay(&s) {
                Some(relay) if ok => peers_see(&relay).await,
                _ => None,
            }
        };
        let (exit, peer, cloudflare) = tokio::join!(trace, peers, cloudflare_status(&client));
        let mut w = self.0.relay.lock();
        if w.settings == settings {
            if let Some((ip, country)) = exit {
                w.status.exit_ip = Some(ip);
                w.status.exit_country = country.clone();
                if w.status.country.is_none() {
                    w.status.country = country;
                }
            }
            if let Some((ip, country)) = peer {
                w.status.peer_ip = Some(ip);
                w.status.peer_country = country;
            }
            w.status.cloudflare = cloudflare;
        }
    }
}

/// A Worker that didn't answer in time but sent other bytes `heard` ago works.
fn or_busy(look: Look, heard: Option<Duration>) -> Look {
    if look.state == RelayState::Unreachable && heard.is_some_and(|t| t <= HEARD_LATELY) {
        return Look {
            state: RelayState::Ok,
            busy: true,
            error: None,
            ..look
        };
    }
    look
}

fn failed(state: RelayState, error: String) -> Look {
    Look {
        state,
        ping_ms: None,
        busy: false,
        ip: None,
        colo: None,
        error: Some(error),
    }
}

/// A client that goes the way relayed downloads go: through the same proxy, if there is one.
fn client_for(cfg: &RelayConfig, s: &Settings) -> Result<reqwest::Client, String> {
    let url = Url::parse(cfg.url.trim()).map_err(|_| "not a web address".to_string())?;
    let b = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .pool_idle_timeout(KEPT_OPEN + FRESH)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("Prism/{}", crate::APP_VERSION));
    let own = Settings {
        v2ray: Default::default(),
        ..s.clone()
    };
    let b = match jobs::proxy_for(&own, &url) {
        ProxyConfig::None => b.no_proxy(),
        ProxyConfig::System => b,
        p => match jobs::url_of(p).and_then(|p| reqwest::Proxy::all(p).ok()) {
            Some(p) => b.proxy(p),
            None => return Err("the proxy's address can't be used".into()),
        },
    };
    b.build().map_err(|e| e.to_string())
}

fn ask(client: &reqwest::Client, cfg: &RelayConfig, link: Option<&str>) -> reqwest::RequestBuilder {
    let mut url = cfg.url.trim().to_string();
    if let (Some(link), Ok(mut u)) = (link, Url::parse(&url)) {
        u.query_pairs_mut().append_pair("url", link);
        url = u.into();
    }
    let rb = client.get(url);
    if cfg.key.is_empty() {
        rb
    } else {
        rb.header("x-proxy-key", &cfg.key)
    }
}

async fn look(client: &reqwest::Client, cfg: &RelayConfig, warm: bool) -> Look {
    let mut found = None;
    for _ in 0..if warm { 1 } else { 2 } {
        let began = Instant::now();
        let r = match ask(client, cfg, None).send().await {
            Ok(r) => r,
            Err(e) => {
                let why = if e.is_timeout() {
                    "no answer in time"
                } else {
                    "no connection"
                };
                return failed(RelayState::Unreachable, why.into());
            }
        };
        let ms = u32::try_from(began.elapsed().as_millis()).unwrap_or(u32::MAX);
        let ip = r
            .remote_addr()
            .map(|a| a.ip())
            // A proxy on this computer or network, not the Worker.
            .filter(|ip| !local(*ip))
            .map(|ip| ip.to_string());
        let (status, headers) = (r.status().as_u16(), r.headers().clone());
        // Read to its end, so that the connection can be used again.
        let body = r.text().await.unwrap_or_default();
        let (state, error) = verdict(status, &headers, &body);
        found = Some(Look {
            state,
            ping_ms: Some(ms.max(1)),
            busy: false,
            ip,
            colo: colo_of(&headers),
            error,
        });
    }
    found.unwrap_or_else(|| failed(RelayState::Unreachable, "no connection".into()))
}

/// What the answer to a request without a link says about the Worker.
fn verdict(status: u16, headers: &HeaderMap, body: &str) -> (RelayState, Option<String>) {
    let own_error = headers.get("x-relay-error").and_then(|v| v.to_str().ok());
    match (status, own_error) {
        (_, Some("key")) => (RelayState::Key, None),
        (400, None) if body.contains("?url=") => (RelayState::Ok, None),
        (_, Some(e)) => (RelayState::Error, Some(e.to_string())),
        // Cloudflare's own page for a Worker that fails: "Error 1101".
        _ => (RelayState::Error, Some(format!("HTTP {status}"))),
    }
}

/// Where the Worker ran: its region's data centre if it has one, else the one that was reached
/// (`cf-ray: 8f2c1a-BOM` ends in its airport code).
fn colo_of(headers: &HeaderMap) -> Option<String> {
    if let Some(colo) = prism_engine::placement_colo(headers) {
        return Some(colo);
    }
    let ray = headers.get("cf-ray")?.to_str().ok()?;
    let code = ray.rsplit_once('-')?.1.trim();
    (code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())).then(|| code.to_string())
}

fn local(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local()
        }
    }
}

/// The address (and country) sites see the Worker come from: a page that shows it, fetched
/// through it.
async fn exit_of(client: &reqwest::Client, cfg: &RelayConfig) -> Option<(String, Option<String>)> {
    tracing::info!("connection: asking ipinfo.io through the relay which address sites see");
    if let Ok(r) = ask(client, cfg, Some(WHERE_AM_I)).send().await
        && r.status().is_success()
        && let Ok(text) = r.text().await
        && let Some(found) = ipinfo_answer(&text)
    {
        return Some(found);
    }
    tracing::info!(
        "connection: asking www.cloudflare.com through the relay which address sites see"
    );
    let r = ask(client, cfg, Some(TRACE)).send().await.ok()?;
    if !r.status().is_success() {
        return None;
    }
    trace_answer(&r.text().await.ok()?)
}

/// The address (and country) torrent peers see: the same question over the torrents' tunnel.
async fn peers_see(relay: &RelayConfig) -> Option<(String, Option<String>)> {
    tracing::info!(
        "connection: asking ipinfo.io through the relay's tunnel which address peers see"
    );
    let page = Url::parse(WHERE_AM_I_HTTP).ok()?;
    // Now and then the tunnel refuses a connection; the next one works.
    for _ in 0..3 {
        match prism_engine::tunnel_get(relay, &page).await {
            Ok(text) => return ipinfo_answer(&text),
            Err(e) => tracing::info!("connection: the relay's tunnel gave no address: {e}"),
        }
    }
    None
}

/// `{"ip": "…", "country": "JP", …}`
pub(super) fn ipinfo_answer(text: &str) -> Option<(String, Option<String>)> {
    let v: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
    let ip: std::net::IpAddr = v["ip"].as_str()?.parse().ok()?;
    let country = v["country"]
        .as_str()
        .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()))
        .map(str::to_string);
    Some((ip.to_string(), country))
}

fn trace_answer(text: &str) -> Option<(String, Option<String>)> {
    let value = |name: &str| {
        text.lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.trim().to_string())
    };
    let ip = value("ip").filter(|ip| ip.parse::<std::net::IpAddr>().is_ok())?;
    let country =
        value("loc").filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()));
    Some((ip, country))
}

async fn cloudflare_status(client: &reqwest::Client) -> Option<String> {
    tracing::info!("connection: reading Cloudflare's status at www.cloudflarestatus.com");
    let r = client.get(CLOUDFLARE_STATUS).send().await.ok()?;
    let v: serde_json::Value = r.json().await.ok()?;
    let level = v["status"]["indicator"].as_str()?;
    ["none", "minor", "major", "critical"]
        .contains(&level)
        .then(|| level.to_string())
}

/// City and country of the larger data centres; the others show their code.
fn place_of(colo: &str) -> Option<(&'static str, &'static str)> {
    PLACES
        .iter()
        .find(|(code, _, _)| *code == colo)
        .map(|(_, city, country)| (*city, *country))
}

#[rustfmt::skip]
const PLACES: &[(&str, &str, &str)] = &[
    ("BOM", "Mumbai", "IN"), ("DEL", "New Delhi", "IN"), ("MAA", "Chennai", "IN"), ("BLR", "Bengaluru", "IN"),
    ("HYD", "Hyderabad", "IN"), ("CCU", "Kolkata", "IN"), ("AMD", "Ahmedabad", "IN"), ("COK", "Kochi", "IN"),
    ("NAG", "Nagpur", "IN"), ("PAT", "Patna", "IN"), ("KNU", "Kanpur", "IN"), ("BBI", "Bhubaneswar", "IN"),
    ("IXC", "Chandigarh", "IN"), ("CMB", "Colombo", "LK"), ("DAC", "Dhaka", "BD"), ("KTM", "Kathmandu", "NP"),
    ("KHI", "Karachi", "PK"), ("LHE", "Lahore", "PK"), ("SIN", "Singapore", "SG"), ("KUL", "Kuala Lumpur", "MY"),
    ("CGK", "Jakarta", "ID"), ("BKK", "Bangkok", "TH"), ("SGN", "Ho Chi Minh City", "VN"), ("HAN", "Hanoi", "VN"),
    ("MNL", "Manila", "PH"), ("HKG", "Hong Kong", "HK"), ("TPE", "Taipei", "TW"), ("NRT", "Tokyo", "JP"),
    ("KIX", "Osaka", "JP"), ("ICN", "Seoul", "KR"), ("SYD", "Sydney", "AU"), ("MEL", "Melbourne", "AU"),
    ("AKL", "Auckland", "NZ"), ("DXB", "Dubai", "AE"), ("DOH", "Doha", "QA"), ("RUH", "Riyadh", "SA"),
    ("JED", "Jeddah", "SA"), ("TLV", "Tel Aviv", "IL"), ("ZDM", "Ramallah", "PS"), ("BTS", "Bratislava", "SK"), ("IST", "Istanbul", "TR"), ("CAI", "Cairo", "EG"),
    ("LOS", "Lagos", "NG"), ("NBO", "Nairobi", "KE"), ("JNB", "Johannesburg", "ZA"), ("CPT", "Cape Town", "ZA"),
    ("LHR", "London", "GB"), ("MAN", "Manchester", "GB"), ("DUB", "Dublin", "IE"), ("CDG", "Paris", "FR"),
    ("MRS", "Marseille", "FR"), ("FRA", "Frankfurt", "DE"), ("DUS", "Düsseldorf", "DE"), ("HAM", "Hamburg", "DE"),
    ("MUC", "Munich", "DE"), ("TXL", "Berlin", "DE"), ("AMS", "Amsterdam", "NL"), ("BRU", "Brussels", "BE"),
    ("ZRH", "Zurich", "CH"), ("VIE", "Vienna", "AT"), ("PRG", "Prague", "CZ"), ("WAW", "Warsaw", "PL"),
    ("BUD", "Budapest", "HU"), ("OTP", "Bucharest", "RO"), ("SOF", "Sofia", "BG"), ("ATH", "Athens", "GR"),
    ("MXP", "Milan", "IT"), ("FCO", "Rome", "IT"), ("MAD", "Madrid", "ES"), ("BCN", "Barcelona", "ES"),
    ("LIS", "Lisbon", "PT"), ("CPH", "Copenhagen", "DK"), ("ARN", "Stockholm", "SE"), ("OSL", "Oslo", "NO"),
    ("HEL", "Helsinki", "FI"), ("KBP", "Kyiv", "UA"), ("DME", "Moscow", "RU"), ("LED", "Saint Petersburg", "RU"),
    ("EWR", "Newark", "US"), ("IAD", "Ashburn", "US"), ("ATL", "Atlanta", "US"), ("MIA", "Miami", "US"),
    ("ORD", "Chicago", "US"), ("DFW", "Dallas", "US"), ("DEN", "Denver", "US"), ("LAX", "Los Angeles", "US"),
    ("SJC", "San Jose", "US"), ("SEA", "Seattle", "US"), ("BOS", "Boston", "US"), ("YYZ", "Toronto", "CA"),
    ("YUL", "Montreal", "CA"), ("YVR", "Vancouver", "CA"), ("MEX", "Mexico City", "MX"), ("BOG", "Bogotá", "CO"),
    ("LIM", "Lima", "PE"), ("SCL", "Santiago", "CL"), ("EZE", "Buenos Aires", "AR"), ("GRU", "São Paulo", "BR"),
    ("GIG", "Rio de Janeiro", "BR"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(list: &[(&'static str, &'static str)]) -> HeaderMap {
        list.iter()
            .map(|(k, v)| {
                (
                    reqwest::header::HeaderName::from_static(k),
                    reqwest::header::HeaderValue::from_static(v),
                )
            })
            .collect()
    }

    #[test]
    fn the_answer_tells_what_is_wrong() {
        let none = headers(&[]);
        assert_eq!(
            verdict(400, &none, "missing or invalid ?url=\n"),
            (RelayState::Ok, None)
        );
        assert_eq!(
            verdict(403, &headers(&[("x-relay-error", "key")]), "forbidden\n").0,
            RelayState::Key
        );
        let broken = headers(&[("x-relay-error", "exception")]);
        assert_eq!(
            verdict(500, &broken, "worker error"),
            (RelayState::Error, Some("exception".into()))
        );
        // Another program at that address, or Cloudflare's page for a broken Worker.
        for (status, body) in [(200, "Hello World!"), (400, "Bad Request"), (500, "1101")] {
            assert_eq!(verdict(status, &none, body).0, RelayState::Error, "{body}");
        }
    }

    #[test]
    fn a_relay_that_carries_data_is_busy_not_gone() {
        let secs = |s| Some(Duration::from_secs(s));
        let gone = || failed(RelayState::Unreachable, "no answer in time".into());
        let l = or_busy(gone(), secs(2));
        assert_eq!((l.state, l.busy, l.error), (RelayState::Ok, true, None));
        assert_eq!(or_busy(gone(), secs(60)).state, RelayState::Unreachable);
        assert_eq!(or_busy(gone(), None).state, RelayState::Unreachable);
        // An answer that says something is wrong stays.
        let key = or_busy(failed(RelayState::Key, String::new()), secs(1));
        assert_eq!((key.state, key.busy), (RelayState::Key, false));
    }

    #[test]
    fn places_come_from_the_ray() {
        let at = |ray| colo_of(&headers(&[("cf-ray", ray)]));
        assert_eq!(at("8f2c1a0b9d3e4f5a-BOM").as_deref(), Some("BOM"));
        assert_eq!(place_of("BOM"), Some(("Mumbai", "IN")));
        assert_eq!(at("8f2c1a0b9d3e4f5a"), None);
        assert_eq!(at("abc-<b>"), None);
        assert_eq!(place_of("XXX"), None);
        // A Worker with a region runs elsewhere than where it was reached.
        let placed = headers(&[
            ("cf-ray", "8f2c1a0b9d3e4f5a-BOM"),
            ("cf-placement", "remote-SIN"),
        ]);
        assert_eq!(colo_of(&placed).as_deref(), Some("SIN"));
    }

    #[test]
    fn the_exit_address_is_read_from_ipinfo() {
        let text = r#"{"ip": "192.0.2.4", "city": "Tokyo", "country": "JP", "org": "AS13335"}"#;
        assert_eq!(
            ipinfo_answer(text),
            Some(("192.0.2.4".into(), Some("JP".into())))
        );
        assert_eq!(ipinfo_answer(r#"{"status": 429}"#), None);
        assert_eq!(ipinfo_answer("<html>"), None);
    }

    #[test]
    fn the_exit_address_is_read_from_the_trace() {
        let text = "fl=1\nh=www.cloudflare.com\nip=2a06:98c0:3600::103\nloc=IN\ncolo=BOM\n";
        assert_eq!(
            trace_answer(text),
            Some(("2a06:98c0:3600::103".into(), Some("IN".into())))
        );
        assert_eq!(trace_answer("ip=<script>\nloc=IN"), None);
        assert_eq!(trace_answer("<html>"), None);
    }
}

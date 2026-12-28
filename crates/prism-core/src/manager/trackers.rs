//! Tracker lists that update themselves (Settings › Connection › Torrents): public lists are
//! fetched once a day, the trackers on them are asked whether they work, and those that answer
//! are added to every torrent next to its own and the user's.

use super::{Core, jobs};
use crate::model::now_ms;
use crate::settings::Connection;
use anyhow::{Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::task::JoinSet;
use url::Url;

const FILE: &str = "trackers.json";
const MAX_LIST: usize = 512 * 1024;
/// The most trackers asked at one update, and added to a torrent: each one is a connection for
/// every torrent.
const MAX_ASKED: usize = 150;
const MAX_ADDED: usize = 40;
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const AFTER_A_FAILURE: Duration = Duration::from_secs(60 * 60);
const ANSWER_TIME: Duration = Duration::from_secs(4);

/// What the last update found, kept in the data folder.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct TrackerCache {
    pub updated_at: Option<i64>,
    pub tried_at: Option<i64>,
    pub trackers: Vec<String>,
    /// Trackers on the lists, working or not.
    pub listed: usize,
    pub error: Option<String>,
}

impl TrackerCache {
    pub fn load(data_dir: &Path) -> Self {
        std::fs::read(data_dir.join(FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn due(&self, now: i64) -> bool {
        let wait = if self.error.is_some() {
            AFTER_A_FAILURE
        } else {
            EVERY
        };
        self.tried_at
            // A clock set back counts as due.
            .is_none_or(|t| now < t || now - t >= wait.as_millis() as i64)
    }
}

/// For Settings.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerListStatus {
    /// When the lists were last read (ms since 1970).
    pub updated_at: Option<i64>,
    /// Trackers that work and are added.
    pub working: usize,
    pub listed: usize,
    pub error: Option<String>,
}

/// A tracker the torrent session can use: udp or http(s), on a named or public host.
fn tracker_url(line: &str) -> Option<Url> {
    let url = Url::parse(line.trim()).ok()?;
    let usable = matches!(url.scheme(), "udp" | "http" | "https")
        && match url.host()? {
            // `url` leaves an IPv4 address in a udp:// link as a name.
            url::Host::Domain(d) => match d.parse::<IpAddr>() {
                Ok(ip) => is_public(ip),
                Err(_) => d.contains('.') && !d.ends_with(".local"),
            },
            url::Host::Ipv4(ip) => is_public(ip.into()),
            url::Host::Ipv6(ip) => is_public(ip.into()),
        }
        && (url.scheme() != "udp" || url.port().is_some());
    usable.then_some(url)
}

/// Not this computer or its network: a list from the internet has no business there.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_multicast())
        }
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(v4) => is_public(v4.into()),
            None => {
                !(ip.is_loopback()
                    || ip.is_unspecified()
                    || ip.is_multicast()
                    || ip.is_unique_local()
                    || ip.is_unicast_link_local())
            }
        },
    }
}

/// The trackers of one list: one per line, or separated by commas.
fn parse_list(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in text.split(['\n', '\r', ',']) {
        if let Some(url) = tracker_url(part) {
            let url = url.to_string();
            if !out.contains(&url) {
                out.push(url);
            }
        }
    }
    out
}

/// Whether a UDP tracker answers the first message of BEP 15.
async fn udp_answers(addr: SocketAddr) -> std::io::Result<bool> {
    let local: SocketAddr = if addr.is_ipv4() {
        ([0, 0, 0, 0], 0).into()
    } else {
        ([0u16; 8], 0).into()
    };
    let socket = tokio::net::UdpSocket::bind(local).await?;
    socket.connect(addr).await?;
    let mut id = [0u8; 4];
    getrandom::fill(&mut id).map_err(|e| std::io::Error::other(e.to_string()))?;
    let mut ask = 0x0417_2710_1980u64.to_be_bytes().to_vec();
    ask.extend_from_slice(&[0; 4]);
    ask.extend_from_slice(&id);
    for _ in 0..2 {
        socket.send(&ask).await?;
        let mut answer = [0u8; 64];
        if let Ok(Ok(n)) = tokio::time::timeout(ANSWER_TIME, socket.recv(&mut answer)).await
            && n >= 16
            && answer[..4] == [0; 4]
            && answer[4..8] == id
        {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Core {
    /// The trackers added to every torrent: the user's, then the working ones from the lists.
    pub(crate) fn trackers_to_add(&self, c: &Connection) -> Vec<String> {
        let mut out = c.extra_trackers();
        if c.tracker_lists_enabled {
            for t in self.0.trackers.lock().trackers.iter().take(MAX_ADDED) {
                if !out.contains(t) {
                    out.push(t.clone());
                }
            }
        }
        out
    }

    pub fn tracker_list_status(&self) -> TrackerListStatus {
        let c = self.0.trackers.lock();
        TrackerListStatus {
            updated_at: c.updated_at,
            working: c.trackers.len(),
            listed: c.listed,
            error: c.error.clone(),
        }
    }

    /// The lists are read at once when they're turned on or changed.
    pub(crate) fn tracker_settings_changed(&self, before: &Connection, now: &Connection) {
        let on = |c: &Connection| c.tracker_lists_enabled && c.torrents_enabled;
        if !on(now) || (on(before) && before.tracker_lists == now.tracker_lists) {
            return;
        }
        let _rt = crate::rt::enter();
        let core = self.clone();
        tokio::spawn(async move {
            if let Err(e) = core.update_tracker_lists().await {
                tracing::warn!("tracker lists: {e:#}");
            }
        });
    }

    /// Once a day, but only while torrents are in use.
    pub(crate) fn spawn_tracker_updates(&self) {
        let core = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(60));
            loop {
                tick.tick().await;
                let c = core.settings().connection;
                let running = core.0.torrent.get().is_some()
                    && !core.0.torrent_stopped.load(Ordering::Relaxed);
                let due = core.0.trackers.lock().due(now_ms());
                if c.tracker_lists_enabled
                    && c.torrents_enabled
                    && running
                    && due
                    && let Err(e) = core.update_tracker_lists().await
                {
                    tracing::warn!("tracker lists: {e:#}");
                }
            }
        });
    }

    /// Reads the lists now and asks their trackers whether they work.
    pub async fn update_tracker_lists(&self) -> Result<TrackerListStatus> {
        let _one = self.0.trackers_updating.lock().await;
        ensure!(
            self.settings().connection.torrents_enabled,
            "Torrents are turned off (Settings › Connection › Torrents)."
        );
        let result = self.read_tracker_lists().await;
        let cache = {
            let mut c = self.0.trackers.lock();
            c.tried_at = Some(now_ms());
            match &result {
                Ok((listed, working)) => {
                    c.updated_at = c.tried_at;
                    c.listed = *listed;
                    c.trackers = working.clone();
                    c.error = None;
                }
                // The trackers found before stay in use.
                Err(e) => c.error = Some(format!("{e:#}")),
            }
            c.clone()
        };
        if let Ok(json) = serde_json::to_vec_pretty(&cache)
            && let Err(e) = std::fs::write(self.0.data_dir.join(FILE), json)
        {
            tracing::warn!("could not save the trackers: {e}");
        }
        result?;
        if let Some(t) = self.0.torrent.get() {
            t.set_extra_trackers(self.trackers_to_add(&self.settings().connection));
        }
        Ok(self.tracker_list_status())
    }

    /// How many trackers the lists name, and the ones that work.
    async fn read_tracker_lists(&self) -> Result<(usize, Vec<String>)> {
        let settings = self.settings();
        let mut listed: Vec<String> = Vec::new();
        let mut failed = None;
        let mut read = 0;
        for list in &settings.connection.tracker_lists {
            let Some(url) = Url::parse(list.trim())
                .ok()
                .filter(|u| matches!(u.scheme(), "http" | "https"))
            else {
                failed = Some(anyhow!("{} is not a web address", list.trim()));
                continue;
            };
            let host = url.host_str().unwrap_or_default().to_string();
            tracing::info!("connection: reading the tracker list at {host}");
            match self
                .fetch_small(url, MAX_LIST, Duration::from_secs(30))
                .await
            {
                Ok(r) if (200..300).contains(&r.status) => {
                    read += 1;
                    for t in parse_list(&String::from_utf8_lossy(&r.bytes)) {
                        if !listed.contains(&t) {
                            listed.push(t);
                        }
                    }
                }
                Ok(r) => failed = Some(anyhow!("{host} answered with HTTP {}", r.status)),
                Err(e) => failed = Some(e.context(format!("could not read the list at {host}"))),
            }
        }
        if listed.is_empty() {
            return Err(match failed {
                Some(e) => e,
                None if read > 0 => anyhow!("the lists name no trackers"),
                None => anyhow!("there is no list to read"),
            });
        }
        let count = listed.len();
        listed.truncate(MAX_ASKED);
        // With peers behind a proxy or the relay, the trackers aren't contacted from here just to
        // ask: all of them are used.
        if jobs::torrent_relay(&settings).is_some() || jobs::torrent_proxy_url(&settings).is_some()
        {
            tracing::info!("connection: trackers not asked (peers go through a proxy)");
            return Ok((count, listed));
        }
        tracing::info!(
            "connection: asking {} trackers from the lists whether they work",
            listed.len()
        );
        let mut asked = JoinSet::new();
        for (i, tracker) in listed.iter().cloned().enumerate() {
            let core = self.clone();
            asked.spawn(async move { core.tracker_works(&tracker).await.then_some(i) });
        }
        let mut works: Vec<usize> = asked.join_all().await.into_iter().flatten().collect();
        works.sort_unstable();
        tracing::info!("{} of {} trackers work", works.len(), listed.len());
        if works.is_empty() {
            // More likely this network blocks the question than that every tracker is gone.
            return Ok((count, listed));
        }
        Ok((
            count,
            works.into_iter().map(|i| listed[i].clone()).collect(),
        ))
    }

    async fn tracker_works(&self, tracker: &str) -> bool {
        let Ok(url) = Url::parse(tracker) else {
            return false;
        };
        if url.scheme() == "udp" {
            let (Some(host), Some(port)) = (url.host_str(), url.port()) else {
                return false;
            };
            let host = host.trim_matches(['[', ']']);
            let Ok(Ok(found)) =
                tokio::time::timeout(ANSWER_TIME, tokio::net::lookup_host((host, port))).await
            else {
                return false;
            };
            let mut found: Vec<SocketAddr> = found.filter(|a| is_public(a.ip())).collect();
            found.sort_by_key(|a| a.is_ipv6());
            let Some(addr) = found.first() else {
                return false;
            };
            return udp_answers(*addr).await.unwrap_or(false);
        }
        // Asked without a torrent, a tracker refuses in its own words; a parked or replaced site
        // sends a web page or "not found".
        match self.fetch_small(url, 64 * 1024, ANSWER_TIME * 2).await {
            Ok(r) => r.status == 400 || r.bytes.first() == Some(&b'd'),
            Err(_) => false,
        }
    }

    async fn fetch_small(
        &self,
        url: Url,
        max: usize,
        time: Duration,
    ) -> Result<prism_engine::SmallResponse> {
        let settings = self.settings();
        let mut req = prism_engine::DownloadRequest::new(url, "");
        req.proxy = Some(jobs::proxy_for(&settings, &req.url));
        let cfg = jobs::engine_config(&settings);
        tokio::time::timeout(time, prism_engine::fetch_small(&cfg, &req, max))
            .await
            .map_err(|_| anyhow!("no answer in time"))?
            .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_read_and_odd_entries_dropped() {
        let text = "udp://tracker.example.org:1337/announce\n\n\
                    # a comment\r\n\
                    https://t.example.com/announce,udp://tracker.example.org:1337/announce\n\
                    wss://web.example.com/announce\n\
                    udp://no-port.example.com/announce\n\
                    http://192.168.1.1/announce\nudp://10.0.0.1:80/announce\nhttp://localhost/announce\n\
                    udp://[::1]:80/announce\nfile:///etc/passwd\n";
        assert_eq!(
            parse_list(text),
            [
                "udp://tracker.example.org:1337/announce",
                "https://t.example.com/announce"
            ]
        );
    }

    #[test]
    fn lists_are_read_daily_and_sooner_after_a_failure() {
        let hour = 3_600_000;
        let mut c = TrackerCache::default();
        assert!(c.due(0), "never read");
        c.tried_at = Some(100 * hour);
        assert!(!c.due(123 * hour));
        assert!(c.due(124 * hour));
        assert!(c.due(99 * hour), "the clock was set back");
        c.error = Some("offline".into());
        assert!(c.due(101 * hour));
    }

    #[tokio::test]
    async fn a_udp_tracker_is_known_by_its_answer() {
        let tracker = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = tracker.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            let (n, from) = tracker.recv_from(&mut buf).await.unwrap();
            assert_eq!(n, 16);
            let mut answer = vec![0u8; 4];
            answer.extend_from_slice(&buf[12..16]);
            answer.extend_from_slice(&[7; 8]);
            tracker.send_to(&answer, from).await.unwrap();
        });
        assert!(udp_answers(addr).await.unwrap());
        // Something else on that port.
        let other = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = other.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            for _ in 0..2 {
                let (_, from) = other.recv_from(&mut buf).await.unwrap();
                other
                    .send_to(b"hello, this is no tracker", from)
                    .await
                    .unwrap();
            }
        });
        assert!(!udp_answers(addr).await.unwrap());
    }
}

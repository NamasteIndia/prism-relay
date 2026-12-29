//! Downloading through a relay such as a Cloudflare Worker ([`crate::RelayConfig`]).
//!
//! A request for `https://host/file` becomes `<relay>?url=https%3A%2F%2Fhost%2Ffile`, with the
//! key in the `x-proxy-key` header (never in the address, so it stays out of logs). The relay
//! follows redirects itself, passes `Range`/`If-Range` through and streams the bytes back, so
//! every segment is a normal range request to the relay. The answer's URL is mapped back to the
//! link, so file names, redirects and mirrors work as they would without the relay.

use std::net::IpAddr;

use reqwest::header::HeaderValue;
use url::{Host, Url};

use crate::error::EngineError;
use crate::request::RelayConfig;

/// Header carrying the relay's key.
pub(crate) const KEY_HEADER: &str = "x-proxy-key";

/// Query parameter carrying the link.
const URL_PARAM: &str = "url";

/// Header in which the relay reports the address it ended up at after redirects (the file
/// server's own link). Every later request goes there, so a one-time link (`?op=dl_go&t=…`) is
/// opened once, as it is without the relay.
pub(crate) const FINAL_URL_HEADER: &str = "x-relay-final-url";

/// Header the relay sets on errors of its own (wrong key, host not allowed, its exception).
pub(crate) const ERROR_HEADER: &str = "x-relay-error";

/// The data centre a Worker with a region ran in, from Cloudflare's `cf-placement` header
/// (`remote-SIN`, or `local-SIN` when it is the one that was reached anyway). `None` for a Worker
/// without a region.
pub fn placement_colo(headers: &reqwest::header::HeaderMap) -> Option<String> {
    let v = headers.get("cf-placement")?.to_str().ok()?;
    let code = v.trim().rsplit_once('-')?.1;
    (code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())).then(|| code.to_string())
}

/// A configured relay.
#[derive(Debug, Clone)]
pub(crate) struct Relay {
    base: Url,
    key: Option<HeaderValue>,
    /// Hosts and domains that connect directly (lower case, no leading dot).
    exclude: Vec<String>,
    /// See [`RelayConfig::strict`].
    strict: bool,
}

impl Relay {
    /// The relay from the engine configuration (`None` when there is none or its address is
    /// empty).
    pub(crate) fn from_config(cfg: Option<&RelayConfig>) -> Result<Option<Self>, EngineError> {
        cfg.filter(|c| !c.url.trim().is_empty())
            .map(Self::new)
            .transpose()
    }

    fn new(cfg: &RelayConfig) -> Result<Self, EngineError> {
        let invalid = |m: String| EngineError::InvalidUrl {
            message: format!("relay: {m}"),
        };
        let base = Url::parse(cfg.url.trim()).map_err(|e| invalid(e.to_string()))?;
        if !matches!(base.scheme(), "http" | "https") || base.host_str().is_none() {
            return Err(invalid("an http(s) address is needed".into()));
        }
        let key = cfg.key.trim();
        let key = if key.is_empty() {
            None
        } else {
            let mut v = HeaderValue::from_str(key).map_err(|e| invalid(e.to_string()))?;
            v.set_sensitive(true);
            Some(v)
        };
        let exclude = cfg
            .exclude
            .iter()
            .map(|d| normalize_site(d))
            .filter(|d| !d.is_empty())
            .collect();
        Ok(Self {
            base,
            key,
            exclude,
            strict: cfg.strict,
        })
    }

    /// Whether downloads must never fall back to a direct connection.
    pub(crate) fn strict(&self) -> bool {
        self.strict
    }

    /// The key to send in [`KEY_HEADER`].
    pub(crate) fn key(&self) -> Option<&HeaderValue> {
        self.key.as_ref()
    }

    /// Whether `url` is an address of the relay itself.
    fn is_relay(&self, url: &Url) -> bool {
        url.scheme() == self.base.scheme()
            && url.host_str() == self.base.host_str()
            && url.port_or_known_default() == self.base.port_or_known_default()
            && url.path() == self.base.path()
    }

    /// Whether a request for `target` goes through the relay. A relay on the internet cannot
    /// reach this computer or its network, so links to local hosts connect directly (unless
    /// the relay itself is local).
    pub(crate) fn covers(&self, target: &Url) -> bool {
        matches!(target.scheme(), "http" | "https")
            && !self.is_relay(target)
            && (!is_local(target) || is_local(&self.base))
            && !self.excludes(target)
    }

    /// Whether `target`'s host is on the exclusion list.
    pub(crate) fn excludes(&self, target: &Url) -> bool {
        site_in_list(target, self.exclude.iter().map(String::as_str))
    }

    /// The link an answer of the relay belongs to: the file server's address the relay reports
    /// after following redirects, else the link that was asked for.
    pub(crate) fn response_target(&self, url: &Url, headers: &reqwest::header::HeaderMap) -> Url {
        if self.is_relay(url)
            && let Some(u) = headers
                .get(FINAL_URL_HEADER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| Url::parse(s.trim()).ok())
                .filter(|u| matches!(u.scheme(), "http" | "https") && !self.is_relay(u))
        {
            return u;
        }
        self.unwrap(url)
    }

    /// The relay address that fetches `target`.
    pub(crate) fn wrap(&self, target: &Url) -> Url {
        let mut u = self.base.clone();
        u.query_pairs_mut().append_pair(URL_PARAM, target.as_str());
        u
    }

    /// The link behind a relay address (any other address is returned as it is).
    pub(crate) fn unwrap(&self, url: &Url) -> Url {
        if self.is_relay(url)
            && let Some(target) = url
                .query_pairs()
                .filter(|(k, _)| k == URL_PARAM)
                .last()
                .and_then(|(_, v)| Url::parse(&v).ok())
        {
            return target;
        }
        url.clone()
    }
}

/// Whether `url`'s host is one of `sites` or a subdomain of one.
pub(crate) fn site_in_list<'a>(url: &Url, sites: impl Iterator<Item = &'a str>) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    sites.map(normalize_site).any(|d| {
        !d.is_empty()
            && (host == d || host.strip_suffix(d.as_str()).is_some_and(|p| p.ends_with('.')))
    })
}

/// `https://www.Example.com/x` or `.example.com` → `www.example.com` / `example.com`.
pub(crate) fn normalize_site(s: &str) -> String {
    let s = s.trim();
    let host = Url::parse(s)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| s.split(['/', ':']).next().unwrap_or("").to_owned());
    host.trim_matches('.').to_ascii_lowercase()
}

/// This computer or its local network.
pub(crate) fn is_local(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost"
                || [".localhost", ".local", ".lan", ".home.arpa", ".internal"]
                    .iter()
                    .any(|s| d.ends_with(s))
                || !d.contains('.')
        }
        Some(Host::Ipv4(ip)) => is_local_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => is_local_ip(IpAddr::V6(ip)),
        None => true,
    }
}

fn is_local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                // 100.64.0.0/10, carrier-grade NAT (Tailscale and the like).
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_local_ip(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || (first & 0xfe00) == 0xfc00 // unique local
                || (first & 0xffc0) == 0xfe80 // link local
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relay(url: &str, key: &str) -> Relay {
        Relay::from_config(Some(&RelayConfig {
            exclude: Vec::new(),
            strict: false,
            url: url.into(),
            key: key.into(),
        }))
        .unwrap()
        .unwrap()
    }

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn the_region_comes_from_the_placement_header() {
        let mut h = reqwest::header::HeaderMap::new();
        assert_eq!(placement_colo(&h), None);
        for (v, colo) in [("remote-SIN", Some("SIN")), ("local-BOM", Some("BOM")), ("none", None)] {
            h.insert("cf-placement", v.parse().unwrap());
            assert_eq!(placement_colo(&h).as_deref(), colo, "{v}");
        }
    }

    #[test]
    fn excluded_sites_go_direct() {
        let r = Relay::from_config(Some(&RelayConfig {
            exclude: vec!["https://DevUploads.com/x".into(), "s1.upfiles.download".into()],
            strict: false,
            url: "https://dl.me.workers.dev/".into(),
            key: "k".into(),
        }))
        .unwrap()
        .unwrap();
        assert!(!r.covers(&u("https://devuploads.com/?op=dl_go")));
        assert!(!r.covers(&u("https://du1.devuploads.com/file.apk")));
        assert!(!r.covers(&u("https://s1.upfiles.download/a")));
        assert!(r.covers(&u("https://s2.upfiles.download/a")));
        assert!(r.covers(&u("https://notdevuploads.com/a")));
    }

    #[test]
    fn segments_follow_the_final_url_the_worker_reports() {
        let r = relay("https://dl.me.workers.dev/", "k");
        let target = u("https://devuploads.com/?op=dl_go&t=once");
        let relayed = r.wrap(&target);
        let mut h = reqwest::header::HeaderMap::new();
        assert_eq!(r.response_target(&relayed, &h), target);
        h.insert(FINAL_URL_HEADER, "https://du1.devuploads.com/d/f.apk".parse().unwrap());
        assert_eq!(r.response_target(&relayed, &h), u("https://du1.devuploads.com/d/f.apk"));
        // Only http(s), and only from the relay itself.
        h.insert(FINAL_URL_HEADER, "file:///etc/passwd".parse().unwrap());
        assert_eq!(r.response_target(&relayed, &h), target);
    }

    #[test]
    fn empty_or_invalid_addresses() {
        assert!(Relay::from_config(None).unwrap().is_none());
        let empty = RelayConfig {
            exclude: Vec::new(),
            strict: false,
            url: "  ".into(),
            key: "k".into(),
        };
        assert!(Relay::from_config(Some(&empty)).unwrap().is_none());
        for bad in ["not a url", "ftp://relay.example/", "file:///tmp/x"] {
            let c = RelayConfig {
                exclude: Vec::new(),
            strict: false,
                url: bad.into(),
                key: String::new(),
            };
            assert!(Relay::from_config(Some(&c)).is_err(), "{bad}");
        }
        let newline = RelayConfig {
            exclude: Vec::new(),
            strict: false,
            url: "https://relay.example/".into(),
            key: "a\nb".into(),
        };
        assert!(Relay::from_config(Some(&newline)).is_err());
    }

    #[test]
    fn wraps_and_unwraps() {
        let r = relay("https://dl.me.workers.dev/", "secret");
        let link = u("https://example.com:183/d/a%20b/file%20name.apk?x=1&y=%2F");
        let wrapped = r.wrap(&link);
        assert_eq!(wrapped.host_str(), Some("dl.me.workers.dev"));
        assert!(!wrapped.as_str().contains("secret"));
        assert_eq!(r.unwrap(&wrapped), link);
        assert_eq!(r.key().unwrap().to_str().unwrap(), "secret");
        assert!(r.key().unwrap().is_sensitive());
        // Other addresses stay as they are.
        assert_eq!(r.unwrap(&link), link);
        assert_eq!(
            r.unwrap(&u("https://dl.me.workers.dev/other?url=https://x.org/")),
            u("https://dl.me.workers.dev/other?url=https://x.org/")
        );
    }

    #[test]
    fn keeps_the_relays_own_query() {
        let r = relay("https://dl.me.workers.dev/?key=abc", "");
        assert!(r.key().is_none());
        let link = u("https://example.com/f.zip");
        let wrapped = r.wrap(&link);
        assert!(wrapped.as_str().starts_with("https://dl.me.workers.dev/?key=abc&url="));
        assert_eq!(r.unwrap(&wrapped), link);
    }

    #[test]
    fn which_links_go_through_it() {
        let r = relay("https://dl.me.workers.dev/", "");
        assert!(r.covers(&u("https://github.com/a/b/releases/download/v1/x.zip")));
        assert!(r.covers(&u("http://93.184.215.14/file.bin")));
        for local in [
            "http://localhost:8080/f",
            "http://127.0.0.1/f",
            "http://192.168.1.10/f",
            "http://10.0.0.2/f",
            "http://172.16.5.5/f",
            "http://100.100.1.1/f",
            "http://[::1]/f",
            "http://[fd00::1]/f",
            "http://[::ffff:192.168.0.1]/f",
            "http://nas.local/f",
            "http://printer.lan/f",
            "http://intranet/f",
        ] {
            assert!(!r.covers(&u(local)), "{local}");
        }
        assert!(!r.covers(&u("https://dl.me.workers.dev/?url=x")));
        assert!(!r.covers(&u("ftp://example.com/f")));

        // A relay on the local network may fetch local links too.
        let lan = relay("http://192.168.1.2:8787/", "");
        assert!(lan.covers(&u("http://192.168.1.10/f")));
    }
}

//! What the built-in browser blocks: ads (EasyList) and trackers (EasyPrivacy), decided by Brave's `adblock`.
//!
//! The lists are downloaded when the browser is first opened and again after a few days. Until then, and without a
//! network, [`FIRST`] covers the most common hosts.

use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use adblock::lists::ParseOptions;
use adblock::request::Request;
use adblock::{Engine, FilterSet};
use prism_engine::{DownloadRequest, EngineConfig, Url, fetch_small_file};
use serde_json::{Value, json};

/// Name, address, and hosts to block before the list is there.
const LISTS: [(&str, &str, &[&str]); 2] = [
    (
        "ads",
        "https://easylist.to/easylist/easylist.txt",
        &[
            "doubleclick.net",
            "googlesyndication.com",
            "googleadservices.com",
            "adservice.google.com",
            "adnxs.com",
            "amazon-adsystem.com",
            "criteo.com",
            "criteo.net",
            "taboola.com",
            "outbrain.com",
            "pubmatic.com",
            "rubiconproject.com",
            "openx.net",
            "popads.net",
            "propellerads.com",
            "adsterra.com",
        ],
    ),
    (
        "trackers",
        "https://easylist.to/easylist/easyprivacy.txt",
        &[
            "google-analytics.com",
            "googletagmanager.com",
            "scorecardresearch.com",
            "quantserve.com",
            "hotjar.com",
            "mixpanel.com",
            "segment.io",
            "fullstory.com",
            "clarity.ms",
            "mc.yandex.ru",
            "connect.facebook.net",
            "bat.bing.com",
        ],
    ),
];

/// The lists ask to be read again after this long.
const FRESH: Duration = Duration::from_secs(4 * 24 * 3600);

/// Far above what the lists have today (2 to 4 MB).
const MOST: usize = 24 << 20;

/// Parts of a link that only tell the site where a visitor came from.
const TRACKING: [&str; 20] = [
    "fbclid",
    "gclid",
    "gclsrc",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "yclid",
    "twclid",
    "ttclid",
    "igshid",
    "igsh",
    "mc_cid",
    "mc_eid",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "vero_id",
    "oly_enc_id",
    "oly_anon_id",
];

struct Lists {
    ads: Engine,
    trackers: Engine,
    /// Read from a downloaded list, not from the few built-in hosts.
    full: [bool; 2],
}

pub(crate) struct Shield {
    folder: PathBuf,
    lists: RwLock<Arc<Lists>>,
}

fn engine(text: Option<String>, first: &[&str]) -> Engine {
    let mut set = FilterSet::new(false);
    match text {
        Some(t) => {
            set.add_filter_list(t, ParseOptions::default());
        }
        None => set.add_filters(
            first.iter().map(|h| format!("||{h}^$third-party")),
            ParseOptions::default(),
        ),
    }
    Engine::new_with_filter_set(set)
}

impl Shield {
    /// Starts with the built-in hosts; [`Shield::refresh`] reads the lists.
    pub(crate) fn new(folder: PathBuf) -> Self {
        let lists = Lists {
            ads: engine(None, LISTS[0].2),
            trackers: engine(None, LISTS[1].2),
            full: [false; 2],
        };
        Self {
            folder,
            lists: RwLock::new(Arc::new(lists)),
        }
    }

    fn lists(&self) -> Arc<Lists> {
        self.lists
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Reads the saved lists, then downloads those that are missing or old. Takes a few seconds.
    pub(crate) async fn refresh(&self, cfg: &EngineConfig) {
        if self.lists().full != [true; 2] {
            self.read();
        }
        let mut new = false;
        for (name, url, _) in LISTS {
            let file = self.folder.join(name);
            let age = std::fs::metadata(&file)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|m| m.elapsed().ok());
            if age.is_some_and(|a| a < FRESH) {
                continue;
            }
            tracing::info!(
                "connection: downloading the browser's list against {name} from easylist.to"
            );
            let url = Url::parse(url).expect("a valid address");
            match fetch_small_file(cfg, &DownloadRequest::new(url, ""), MOST).await {
                // A sign-in page of a public Wi-Fi is no list.
                Ok(f) if f.bytes.starts_with(b"[Adblock") => {
                    let tmp = file.with_extension("tmp");
                    let saved = std::fs::create_dir_all(&self.folder)
                        .and_then(|()| std::fs::write(&tmp, &f.bytes))
                        .and_then(|()| std::fs::rename(&tmp, &file));
                    match saved {
                        Ok(()) => new = true,
                        Err(e) => tracing::warn!("the list against {name} can't be saved: {e}"),
                    }
                }
                Ok(_) => tracing::warn!("the answer for {name} isn't a filter list"),
                Err(e) => tracing::warn!("the list against {name} can't be downloaded: {e}"),
            }
        }
        if new {
            self.read();
        }
    }

    fn read(&self) {
        let text = |n: usize| std::fs::read_to_string(self.folder.join(LISTS[n].0)).ok();
        let (ads, trackers) = (text(0), text(1));
        if ads.is_none() && trackers.is_none() {
            return;
        }
        let full = [ads.is_some(), trackers.is_some()];
        let lists = Lists {
            ads: engine(ads, LISTS[0].2),
            trackers: engine(trackers, LISTS[1].2),
            full,
        };
        *self.lists.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(lists);
    }

    pub(crate) fn state(&self) -> Value {
        json!({ "full": self.lists().full == [true; 2] })
    }

    /// Whether a page may load `url`: `None`, or what it is ("ads", "trackers").
    pub(crate) fn block(
        &self,
        url: &str,
        page: &str,
        kind: &str,
        ads: bool,
        trackers: bool,
    ) -> Option<&'static str> {
        let lists = self.lists();
        // Android doesn't always say what a request is for; then it may be either of these.
        let kinds: &[&str] = match kind {
            "" => &["script", "xmlhttprequest"],
            _ => &[kind],
        };
        kinds.iter().find_map(|kind| {
            let r = Request::new(url, page, kind, "get").ok()?;
            if ads && lists.ads.check_network_request(&r).should_block() {
                Some("ads")
            } else if trackers && lists.trackers.check_network_request(&r).should_block() {
                Some("trackers")
            } else {
                None
            }
        })
    }

    /// Styles that hide the empty places ads leave on a page with these classes and ids.
    pub(crate) fn hide(&self, page: &str, classes: &[String], ids: &[String]) -> String {
        let lists = self.lists();
        let own = lists.ads.url_cosmetic_resources(page);
        let mut all: Vec<String> = own.hide_selectors.iter().cloned().collect();
        if !own.generichide {
            all.extend(
                lists
                    .ads
                    .hidden_class_id_selectors(classes, ids, &own.exceptions),
            );
        }
        // One rule each: a browser drops a whole rule for one selector it doesn't know.
        all.iter()
            .filter(|s| !s.contains(['{', '}']))
            .map(|s| format!("{s}{{display:none!important}}"))
            .collect()
    }
}

/// The link without [`TRACKING`]. Everything else stays as it was written.
pub(crate) fn clean(url: &str) -> String {
    let (rest, hash) = match url.find('#') {
        Some(at) => url.split_at(at),
        None => (url, ""),
    };
    let Some((path, query)) = rest.split_once('?') else {
        return url.to_owned();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|p| {
            let name = p.split('=').next().unwrap_or_default().to_ascii_lowercase();
            !name.starts_with("utm_") && !TRACKING.contains(&name.as_str())
        })
        .collect();
    let query = kept.join("&");
    if query.is_empty() {
        format!("{path}{hash}")
    } else {
        format!("{path}?{query}{hash}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://news.example/story";

    #[test]
    fn common_hosts_are_blocked_before_the_lists_are_there() {
        let dir = tempfile::tempdir().unwrap();
        let s = Shield::new(dir.path().into());
        let ad = "https://securepubads.g.doubleclick.net/tag/js/gpt.js";
        let tracker = "https://www.googletagmanager.com/gtag/js?id=G-1";
        assert_eq!(s.block(ad, PAGE, "script", true, true), Some("ads"));
        assert_eq!(s.block(tracker, PAGE, "", true, true), Some("trackers"));
        // Each switch only turns off its own.
        assert_eq!(s.block(ad, PAGE, "script", false, true), None);
        assert_eq!(s.block(tracker, PAGE, "script", true, false), None);
        assert_eq!(
            s.block("https://news.example/a.js", PAGE, "", true, true),
            None
        );
        // A site itself isn't blocked from its own pages.
        assert_eq!(
            s.block(
                "https://criteo.com/a.js",
                "https://criteo.com/",
                "script",
                true,
                true
            ),
            None
        );
    }

    #[test]
    fn a_list_blocks_and_hides() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("ads"),
            "[Adblock Plus 2.0]\n||ads.test^\n@@||ads.test/ok.js\n##.ad-box\nnews.example##.promo\n",
        )
        .unwrap();
        let s = Shield::new(dir.path().into());
        s.read();
        assert_eq!(
            s.block("https://ads.test/a.js", PAGE, "script", true, true),
            Some("ads")
        );
        assert_eq!(
            s.block("https://ads.test/ok.js", PAGE, "script", true, true),
            None
        );
        let css = s.hide(PAGE, &["ad-box".into(), "text".into()], &[]);
        assert!(css.contains(".promo{display:none!important}"), "{css}");
        assert!(css.contains(".ad-box{display:none!important}"), "{css}");
        assert!(
            !s.hide("https://other.example/", &["text".into()], &[])
                .contains("promo")
        );
        // The other list isn't there yet: its built-in hosts still count.
        assert_eq!(
            s.block("https://www.google-analytics.com/g", PAGE, "", true, true),
            Some("trackers")
        );
    }

    #[test]
    fn links_lose_only_what_tracks() {
        assert_eq!(
            clean("https://a.test/p?id=1&utm_source=x&q=a%20b&fbclid=Z#top"),
            "https://a.test/p?id=1&q=a%20b#top"
        );
        assert_eq!(clean("https://a.test/p?gclid=1"), "https://a.test/p");
        assert_eq!(
            clean("https://a.test/?q=utm_source"),
            "https://a.test/?q=utm_source"
        );
        assert_eq!(
            clean("https://a.test/#a?fbclid=1"),
            "https://a.test/#a?fbclid=1"
        );
    }
}

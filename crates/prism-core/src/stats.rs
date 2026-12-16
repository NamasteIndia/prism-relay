//! Download statistics (Settings › Statistics): how much was downloaded, on which days, from
//! which sites and of which kind. Only totals are kept, on this computer: a download counts
//! once it finishes, and removing it from the list later doesn't take it out of them.

use crate::model::{DownloadItem, Timestamp};
use chrono::{Local, TimeZone};
use serde::Serialize;

/// What one finished download adds to the statistics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatEntry {
    /// The day it finished, on this computer's clock (`2026-12-02`).
    pub day: String,
    /// The site it came from (`example.com`), "BitTorrent" for a magnet link, else empty.
    pub host: String,
    pub category: String,
    pub bytes: u64,
}

impl StatEntry {
    /// The entry of a finished download: the day it finished (else the day it was added).
    pub fn of(item: &DownloadItem) -> Self {
        Self {
            day: local_day(item.finished_at.unwrap_or(item.added_at)),
            host: site_of(item),
            category: item.category.clone(),
            bytes: item.size.unwrap_or(item.downloaded).max(item.downloaded),
        }
    }
}

/// Files and bytes of one day, site or category.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Total {
    /// The day, site or category id; empty for the grand total.
    pub key: String,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Statistics {
    /// Every day something finished, oldest first.
    pub days: Vec<Total>,
    /// The sites most was downloaded from, most first.
    pub hosts: Vec<Total>,
    /// Every category, most first.
    pub categories: Vec<Total>,
    pub total: Total,
}

/// How many sites the statistics list.
pub const TOP_HOSTS: usize = 8;

fn local_day(ms: Timestamp) -> String {
    Local
        .timestamp_millis_opt(ms)
        .earliest()
        .map(|t| t.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// Where a download came from: the video site's name, else the site of the link that was added
/// (its registrable domain, so du1.devuploads.com and du3.devuploads.com both count as
/// devuploads.com). Worked out when the statistics are read, so older downloads group too.
fn site_of(item: &DownloadItem) -> String {
    if let Some(site) = item.media.as_ref().and_then(|m| m.site.as_deref())
        && !site.trim().is_empty()
    {
        return site.trim().to_string();
    }
    if item.url.starts_with("magnet:") {
        return "BitTorrent".into();
    }
    [Some(item.url.as_str()), item.final_url.as_deref()]
        .into_iter()
        .flatten()
        .filter_map(|u| url::Url::parse(u).ok())
        .find_map(|u| u.host_str().map(site_domain))
        .unwrap_or_default()
}

/// A host's registrable domain under the ICANN part of the Public Suffix List: s12.upfiles.download
/// → upfiles.download, a.b.example.co.uk → example.co.uk. Hosting suffixes in the list's private
/// part are skipped, so a bucket on r2.cloudflarestorage.com counts as cloudflarestorage.com.
/// IP addresses and single-label names stay as they are.
pub(crate) fn site_domain(host: &str) -> String {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') || !host.contains('.') {
        return host;
    }
    // The ICANN suffix: drop labels from the left while the matched suffix is a private one.
    let mut rest = host.as_str();
    let icann_len = loop {
        match psl::suffix(rest.as_bytes()) {
            Some(s) if s.typ() == Some(psl::Type::Private) => match rest.find('.') {
                Some(i) => rest = &rest[i + 1..],
                None => break 0,
            },
            Some(s) if s.is_known() => break s.as_bytes().len(),
            _ => break 0,
        }
    };
    if icann_len == 0 || icann_len >= host.len() {
        return host.trim_start_matches("www.").to_string();
    }
    let head = &host[..host.len() - icann_len - 1];
    let label = head.rsplit('.').next().unwrap_or(head);
    format!("{label}.{}", &host[host.len() - icann_len..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ItemKind, MediaInfo};

    fn item(url: &str) -> DownloadItem {
        DownloadItem {
            url: url.into(),
            kind: ItemKind::Http,
            category: "video".into(),
            size: Some(1000),
            downloaded: 1000,
            added_at: 0,
            ..Default::default()
        }
    }

    #[test]
    fn entries_name_the_site_and_the_day() {
        let mut i = item("https://www.example.com/a.mp4");
        i.finished_at = Some(
            Local
                .with_ymd_and_hms(2026, 12, 2, 23, 30, 0)
                .unwrap()
                .timestamp_millis(),
        );
        let e = StatEntry::of(&i);
        assert_eq!(e.day, "2026-12-02");
        assert_eq!(e.host, "example.com");
        assert_eq!((e.category.as_str(), e.bytes), ("video", 1000));

        // The link that was added names the site, not the server it redirected to.
        i.final_url = Some("https://cdn.example.net/a.mp4".into());
        assert_eq!(StatEntry::of(&i).host, "example.com");
        i.media = Some(MediaInfo {
            site: Some("YouTube".into()),
            ..Default::default()
        });
        assert_eq!(StatEntry::of(&i).host, "YouTube");
        assert_eq!(
            StatEntry::of(&item("magnet:?xt=urn:btih:abc")).host,
            "BitTorrent"
        );
        assert_eq!(StatEntry::of(&item("not a link")).host, "");
    }

    #[test]
    fn servers_group_by_site() {
        for (host, site) in [
            ("du1.devuploads.com", "devuploads.com"),
            ("devuploads.com", "devuploads.com"),
            ("s12.upfiles.download", "upfiles.download"),
            ("www.vexfile.com", "vexfile.com"),
            ("kixjnaa.0123abcd.r2.cloudflarestorage.com", "cloudflarestorage.com"),
            ("a.b.example.co.uk", "example.co.uk"),
            ("user.github.io", "github.io"),
            ("Mirror.Example.COM.", "example.com"),
            ("192.168.1.5", "192.168.1.5"),
            ("localhost", "localhost"),
            ("nas.lan", "nas.lan"),
        ] {
            assert_eq!(site_domain(host), site, "{host}");
        }
        assert_eq!(
            StatEntry::of(&item("https://du3.devuploads.com/f.apk")).host,
            "devuploads.com"
        );
    }
}

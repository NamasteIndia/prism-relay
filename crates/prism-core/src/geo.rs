//! Which country a download's server is in, for the flag in its details.
//!
//! Looks the address up in DB-IP's free "IP to Country Lite" database (CC BY 4.0: the app shows
//! "IP Geolocation by DB-IP" wherever it shows a country), bundled with the app as
//! `geo/dbip-country.mmdb`. The lookup happens on this computer: no address is sent anywhere.
//! Without the file (a development build), every lookup answers `None`.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

static PATH: OnceLock<PathBuf> = OnceLock::new();
static READER: OnceLock<Option<maxminddb::Reader<Vec<u8>>>> = OnceLock::new();

/// Where the database is; call once at startup. The file is read at the first lookup.
pub fn init(path: impl Into<PathBuf>) {
    let _ = PATH.set(path.into());
}

#[derive(Deserialize)]
struct Record<'a> {
    #[serde(borrow, default)]
    country_code: Option<&'a str>,
}

fn reader() -> Option<&'static maxminddb::Reader<Vec<u8>>> {
    READER
        .get_or_init(|| {
            let path = PATH.get()?;
            match open(path) {
                Ok(r) => Some(r),
                Err(e) => {
                    tracing::info!("no server countries: {}: {e}", path.display());
                    None
                }
            }
        })
        .as_ref()
}

fn open(path: &Path) -> Result<maxminddb::Reader<Vec<u8>>, maxminddb::MaxMindDbError> {
    maxminddb::Reader::open_readfile(path)
}

/// The two-letter country code (ISO 3166-1, upper case) of a public address; `None` for a
/// private, local or unknown one.
pub fn country(ip: IpAddr) -> Option<String> {
    country_in(reader()?, ip)
}

fn country_in<S: AsRef<[u8]>>(r: &maxminddb::Reader<S>, ip: IpAddr) -> Option<String> {
    if !is_public(ip) {
        return None;
    }
    let found = r.lookup(ip).ok()?;
    let rec: Record = found.decode().ok()??;
    let code = rec.country_code?;
    (code.len() == 2 && code.bytes().all(|b| b.is_ascii_alphabetic()))
        .then(|| code.to_ascii_uppercase())
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]))
        }
        IpAddr::V6(v6) => {
            let s = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || s & 0xfe00 == 0xfc00
                || s & 0xffc0 == 0xfe80)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_and_local_addresses_have_no_country() {
        for a in [
            "10.1.2.3",
            "192.168.0.1",
            "127.0.0.1",
            "100.64.0.1",
            "::1",
            "fd00::1",
            "fe80::1",
        ] {
            assert!(!is_public(a.parse().unwrap()), "{a}");
        }
        for a in ["8.8.8.8", "1.1.1.1", "2a02:6ea0::1"] {
            assert!(is_public(a.parse().unwrap()), "{a}");
        }
    }

    /// Runs against the real database when `scripts/fetch-geo.mjs` has put it in place.
    #[test]
    fn looks_up_well_known_addresses() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/geo/dbip-country.mmdb");
        let Ok(r) = open(&path) else {
            eprintln!("skipped: no {}", path.display());
            return;
        };
        assert_eq!(
            country_in(&r, "8.8.8.8".parse().unwrap()).as_deref(),
            Some("US")
        );
        assert_eq!(country_in(&r, "10.0.0.1".parse().unwrap()), None);
    }
}

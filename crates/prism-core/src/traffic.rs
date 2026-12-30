//! What went through the relay and the whole-device tunnel (Settings › Relay usage). Amounts only,
//! a row an hour for each kind, way and region, on this computer only.

use crate::manager::Speeds;
use serde::Serialize;
use std::collections::HashMap;

/// Whose bytes they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Link,
    Torrent,
    Device,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Link, Self::Torrent, Self::Device];

    /// As it is stored.
    pub fn name(self) -> &'static str {
        match self {
            Self::Link => "link",
            Self::Torrent => "torrent",
            Self::Device => "device",
        }
    }
}

/// Bytes, and the requests the Worker answered for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Amount {
    pub received: u64,
    pub sent: u64,
    #[serde(skip)]
    pub requests: u64,
}

impl Amount {
    pub fn add(&mut self, other: Self) {
        self.received += other.received;
        self.sent += other.sent;
        self.requests += other.requests;
    }

    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// One stored row.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Slot {
    /// `2026-12-29T14`, on this computer's clock.
    pub hour: String,
    pub kind: Kind,
    /// `relay`, `v2ray`, `proxy` or `direct`.
    pub way: &'static str,
    /// The relay region in use; empty for the main Worker and the other ways.
    pub region: String,
}

/// An hour, a day, a month or the whole range.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrafficPoint {
    /// `2026-12-29T14`, `2026-12-29` or `2026-12`; empty for the whole range.
    pub key: String,
    pub link: Amount,
    pub torrent: Amount,
    pub device: Amount,
}

impl TrafficPoint {
    /// Where a stored kind is added up.
    pub fn of(&mut self, kind: &str) -> &mut Amount {
        match kind {
            "torrent" => &mut self.torrent,
            "device" => &mut self.device,
            _ => &mut self.link,
        }
    }
}

/// The whole device's traffic one way.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WayTotal {
    pub way: String,
    pub received: u64,
    pub sent: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionTotal {
    /// Empty for the main Worker.
    pub region: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrafficHistory {
    pub points: Vec<TrafficPoint>,
    pub total: TrafficPoint,
    /// Most first, like `regions`.
    pub ways: Vec<WayTotal>,
    pub regions: Vec<RegionTotal>,
    /// The first day there is anything from.
    pub since: Option<String>,
    /// Requests to Workers since Cloudflare's day began (midnight UTC).
    pub requests_today: u64,
}

/// The speeds of the last minute.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrafficNow {
    pub link: Speeds,
    pub torrent: Speeds,
    pub device: Speeds,
}

/// Collects amounts until they are stored, and the speeds.
#[derive(Debug, Default)]
pub struct Meter {
    waiting: HashMap<Slot, Amount>,
    /// Moved since the last second, by [`Kind`].
    second: [(u64, u64); 3],
    /// The speed of what is only read every other second.
    steady: (u64, u64),
    now: TrafficNow,
}

impl Meter {
    /// Counts what moved just now.
    pub fn add(&mut self, slot: Slot, amount: Amount) {
        let s = &mut self.second[slot.kind as usize];
        s.0 += amount.received;
        s.1 += amount.sent;
        self.add_past(slot, amount);
    }

    /// Counts what moved over the last moments, without its speed: see [`Self::steady`].
    pub fn add_past(&mut self, slot: Slot, amount: Amount) {
        if !amount.is_empty() {
            self.waiting.entry(slot).or_default().add(amount);
        }
    }

    /// The speed at which the whole device receives and sends beside what [`Self::add`] counts.
    pub fn steady(&mut self, received: u64, sent: u64) {
        self.steady = (received, sent);
    }

    /// A second is over.
    pub fn tick(&mut self) {
        let mut moved = std::mem::take(&mut self.second);
        let device = &mut moved[Kind::Device as usize];
        device.0 += self.steady.0;
        device.1 += self.steady.1;
        for (kind, (received, sent)) in Kind::ALL.into_iter().zip(moved) {
            let speeds = match kind {
                Kind::Link => &mut self.now.link,
                Kind::Torrent => &mut self.now.torrent,
                Kind::Device => &mut self.now.device,
            };
            speeds.push(received, sent);
        }
    }

    pub fn now(&self) -> TrafficNow {
        self.now.clone()
    }

    /// What was counted since the last call.
    pub fn take(&mut self) -> Vec<(Slot, Amount)> {
        self.waiting.drain().collect()
    }
}

/// The history as a table for spreadsheets, in bytes.
pub fn csv(points: &[TrafficPoint]) -> String {
    let mut out = String::from(
        "When,Links received,Links sent,Torrents received,Torrents sent,Whole device received,Whole device sent\r\n",
    );
    for p in points {
        let when = match p.key.split_once('T') {
            Some((day, hour)) => format!("{day} {hour}:00"),
            None => p.key.clone(),
        };
        let n = [p.link, p.torrent, p.device].map(|a| format!("{},{}", a.received, a.sent));
        out.push_str(&format!("{when},{}\r\n", n.join(",")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(kind: Kind) -> Slot {
        Slot {
            hour: "2026-12-30T10".into(),
            kind,
            way: "relay",
            region: String::new(),
        }
    }

    fn amount(received: u64, sent: u64) -> Amount {
        Amount {
            received,
            sent,
            requests: 1,
        }
    }

    #[test]
    fn speeds_are_what_moved_in_a_second() {
        let mut m = Meter::default();
        m.add(slot(Kind::Link), amount(100, 1));
        m.add(slot(Kind::Link), amount(50, 1));
        m.add_past(slot(Kind::Device), amount(5000, 500));
        m.steady(2500, 250);
        m.tick();
        m.tick();
        let now = m.now();
        assert_eq!(now.link.download, [150, 0]);
        assert_eq!(now.link.upload, [2, 0]);
        assert_eq!(now.device.download, [2500, 2500]);
        let mut all = m.take();
        all.sort_by_key(|(s, _)| s.kind.name());
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].1.received, all[1].1.received), (5000, 150));
        assert_eq!(all[1].1.requests, 2);
        assert!(m.take().is_empty());
    }

    #[test]
    fn a_table_for_spreadsheets() {
        let p = TrafficPoint {
            key: "2026-12-30T09".into(),
            link: amount(3, 2),
            device: amount(7, 1),
            ..Default::default()
        };
        let text = csv(&[p]);
        assert_eq!(text.lines().nth(1), Some("2026-12-30 09:00,3,2,0,0,7,1"));
    }
}

//! Counts what goes through the relay and the whole-device tunnel (see [`crate::traffic`]).

use super::Core;
use super::v2ray::Way;
use crate::model::now_ms;
use crate::traffic::{Amount, Kind, Slot, TrafficHistory, TrafficNow, csv};
use crate::usage::{UsageBy, hour_of, is_day};
use anyhow::{Context, Result, ensure};
use prism_engine::Carried;
use std::time::{Duration, Instant};

/// Seconds between two questions to the engine of the whole-device tunnel.
const ASK_EVERY: Duration = Duration::from_secs(2);

/// Asks the engine until it is dropped.
pub(super) struct Counting {
    core: Core,
    task: tokio::task::AbortHandle,
}

impl Drop for Counting {
    fn drop(&mut self) {
        self.task.abort();
        self.core.0.traffic.lock().steady(0, 0);
    }
}

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url.trim())
        .ok()?
        .host_str()
        .map(str::to_string)
}

impl Core {
    /// Takes in what the downloads, the torrents and the relay's tunnel moved.
    fn count_relayed(&self) {
        let moved = prism_engine::take_traffic();
        if moved.is_empty() {
            return;
        }
        let proxy = self.settings().proxy;
        let hour = hour_of(now_ms());
        let mut meter = self.0.traffic.lock();
        for m in moved {
            let (kind, way) = match m.what {
                Carried::Link => (Kind::Link, "relay"),
                Carried::Torrent => (Kind::Torrent, "relay"),
                Carried::Device => (Kind::Device, "relay"),
                Carried::Around => (Kind::Device, "direct"),
            };
            let host = m.host.trim_matches(['[', ']']);
            let region = proxy
                .relay_regions
                .iter()
                .find(|r| host_of(&r.url).is_some_and(|h| h.trim_matches(['[', ']']) == host))
                .map(|r| r.id.clone());
            let slot = Slot {
                hour: hour.clone(),
                kind,
                way,
                region: region.unwrap_or_default(),
            };
            let amount = Amount {
                received: m.received,
                sent: m.sent,
                requests: m.requests,
            };
            meter.add(slot, amount);
        }
    }

    /// Called once a second.
    pub(super) fn count_traffic(&self) {
        self.count_relayed();
        self.0.traffic.lock().tick();
    }

    /// Starts to count what the whole-device tunnel carries, as its engine says on `port`.
    pub(super) fn count_tunnel(&self, port: u16, way: Way) -> Counting {
        let core = self.clone();
        let task = tokio::spawn(async move {
            // Direct to this computer, whatever the settings say.
            let client = match reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(3))
                .build()
            {
                Ok(c) => c,
                Err(e) => return tracing::warn!("the tunnel isn't counted: {e}"),
            };
            let mut before = [Amount::default(); 2];
            let mut at = Instant::now();
            loop {
                tokio::time::sleep(ASK_EVERY).await;
                match carried(&client, port).await {
                    Ok(now) => {
                        core.count_carried(way, before, now, at.elapsed());
                        before = now;
                    }
                    Err(e) => {
                        tracing::debug!("what the tunnel carried: {e:#}");
                        core.0.traffic.lock().steady(0, 0);
                    }
                }
                at = Instant::now();
            }
        });
        Counting {
            core: self.clone(),
            task: task.abort_handle(),
        }
    }

    /// `before` and `now` are what went through the server, and what went directly.
    fn count_carried(&self, way: Way, before: [Amount; 2], now: [Amount; 2], since: Duration) {
        let hour = hour_of(now_ms());
        let mut meter = self.0.traffic.lock();
        let (mut received, mut sent) = (0, 0);
        for (i, way) in [
            match way {
                Way::V2ray => Some("v2ray"),
                Way::Proxy => Some("proxy"),
                // The relay's own tunnel counts that, and knows what went around the relay.
                Way::Relay => None,
            },
            Some("direct"),
        ]
        .into_iter()
        .enumerate()
        {
            let Some(way) = way else { continue };
            let amount = Amount {
                received: now[i].received.saturating_sub(before[i].received),
                sent: now[i].sent.saturating_sub(before[i].sent),
                requests: 0,
            };
            received += amount.received;
            sent += amount.sent;
            let slot = Slot {
                hour: hour.clone(),
                kind: Kind::Device,
                way,
                region: String::new(),
            };
            meter.add_past(slot, amount);
        }
        let secs = since.as_secs_f64().max(1.0);
        meter.steady((received as f64 / secs) as u64, (sent as f64 / secs) as u64);
    }

    pub fn traffic_now(&self) -> TrafficNow {
        self.0.traffic.lock().now()
    }

    /// What was carried from the day `from` to the day `to`, both included.
    pub fn traffic_history(&self, from: &str, to: &str, by: UsageBy) -> Result<TrafficHistory> {
        ensure!(is_day(from) && is_day(to), "not a date");
        self.store_traffic();
        const DAY: i64 = 86_400_000;
        let now = now_ms();
        Ok(self
            .0
            .db
            .traffic(from, to, by, &hour_of(now - now.rem_euclid(DAY)))?)
    }

    /// The history as a table for spreadsheets.
    pub fn traffic_csv(&self, from: &str, to: &str, by: UsageBy) -> Result<String> {
        Ok(csv(&self.traffic_history(from, to, by)?.points))
    }

    pub fn clear_traffic(&self) -> Result<()> {
        self.count_relayed();
        self.0.traffic.lock().take();
        Ok(self.0.db.clear_traffic()?)
    }

    /// Adds what was counted since the last time to the stored hours.
    pub(super) fn store_traffic(&self) {
        self.count_relayed();
        let rows = self.0.traffic.lock().take();
        if !rows.is_empty()
            && let Err(e) = self.0.db.add_traffic(&rows)
        {
            tracing::warn!("relay usage: {e}");
        }
    }
}

/// What the engine carried since it started: through the server, and directly.
async fn carried(client: &reqwest::Client, port: u16) -> Result<[Amount; 2]> {
    let url = format!("http://127.0.0.1:{port}/debug/vars");
    let text = client.get(url).send().await?.text().await?;
    read_carried(&text).context("no numbers in the engine's answer")
}

fn read_carried(text: &str) -> Option<[Amount; 2]> {
    let all: serde_json::Value = serde_json::from_str(text).ok()?;
    let out = all.get("stats")?.get("outbound")?;
    // One that carried nothing yet may be missing.
    let of = |tag: &str| Amount {
        received: out[tag]["downlink"].as_u64().unwrap_or(0),
        sent: out[tag]["uplink"].as_u64().unwrap_or(0),
        requests: 0,
    };
    Some([of("device"), of("around")])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_says_what_it_carried() {
        let text = r#"{"cmdline":["xray"],"memstats":{},"observatory":null,"stats":{"inbound":{},"outbound":{"device":{"downlink":3000206,"uplink":97}},"user":{}}}"#;
        let [device, around] = read_carried(text).unwrap();
        assert_eq!((device.received, device.sent), (3_000_206, 97));
        assert_eq!(around, Amount::default());
        assert!(read_carried("404 page not found").is_none());
    }
}

//! Measures what the app takes of this computer (see [`crate::usage`]) and how fast it transfers.

use super::Core;
use crate::model::{DownloadItem, now_ms};
use crate::usage::{UsageBy, UsageHistory, UsageNow, app_processes, is_day};
use anyhow::{Result, ensure};
use serde::Serialize;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Seconds between two looks at the processes while nobody watches.
const LOOK_EVERY: u64 = 10;
/// Seconds between two writes.
const STORE_EVERY: u64 = 5 * 60;
/// Seconds of speeds kept for the graphs.
const SPEEDS_KEPT: usize = 60;
/// Older hours are forgotten.
const KEEP_DAYS: i64 = 800;

/// The total speeds of the last minute, one a second, oldest first.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Speeds {
    pub download: VecDeque<u64>,
    pub upload: VecDeque<u64>,
}

impl Speeds {
    pub(crate) fn push(&mut self, download: u64, upload: u64) {
        for (list, v) in [(&mut self.download, download), (&mut self.upload, upload)] {
            if list.len() >= SPEEDS_KEPT {
                list.pop_front();
            }
            list.push_back(v);
        }
    }
}

impl Core {
    pub fn speeds(&self) -> Speeds {
        self.0.speeds.lock().clone()
    }

    /// What the app takes now, looked up again unless that was a moment ago.
    pub fn usage_now(&self) -> UsageNow {
        let mut meter = self.0.usage.lock();
        if !meter.is_fresh(Instant::now()) {
            let readings = app_processes();
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
            meter.processes(&readings, Instant::now(), now_ms(), cores);
        }
        meter.last().clone()
    }

    /// Averages and peaks from the day `from` to the day `to`, both included.
    pub fn usage_history(&self, from: &str, to: &str, by: UsageBy) -> Result<UsageHistory> {
        ensure!(is_day(from) && is_day(to), "not a date");
        self.store_usage();
        Ok(self.0.db.usage(from, to, by)?)
    }

    pub fn clear_usage(&self) -> Result<()> {
        self.0.usage.lock().take();
        Ok(self.0.db.clear_usage()?)
    }

    /// Adds what was measured since the last time to the stored hours.
    pub(crate) fn store_usage(&self) {
        let hours = self.0.usage.lock().take();
        if !hours.is_empty()
            && let Err(e) = self.0.db.add_usage(&hours)
        {
            tracing::warn!("resource usage: {e}");
        }
    }

    pub(crate) fn spawn_usage(&self) {
        let core = self.clone();
        tokio::spawn(async move {
            let oldest = chrono::Local::now() - chrono::Duration::days(KEEP_DAYS);
            if let Err(e) = core
                .0
                .db
                .forget_usage(&oldest.format("%Y-%m-%d").to_string())
            {
                tracing::warn!("resource usage: {e}");
            }
            if let Err(e) = core
                .0
                .db
                .forget_traffic(&oldest.format("%Y-%m-%d").to_string())
            {
                tracing::warn!("relay usage: {e}");
            }
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut n = 0u64;
            loop {
                tick.tick().await;
                let (running, down) = core.running_speed();
                let up = if running.is_empty() && !core.is_sharing() {
                    0
                } else {
                    let items: Vec<DownloadItem> =
                        running.iter().filter_map(|id| core.item(id)).collect();
                    core.upload_speed(&items.iter().collect::<Vec<_>>())
                };
                core.0.speeds.lock().push(down, up);
                core.0.usage.lock().speeds(down, up, now_ms());
                core.count_traffic();
                if n.is_multiple_of(LOOK_EVERY) {
                    let c = core.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        c.usage_now();
                        if n > 0 && n.is_multiple_of(STORE_EVERY) {
                            c.store_usage();
                            c.store_traffic();
                        }
                    })
                    .await;
                }
                n += 1;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minute_of_speeds_is_kept() {
        let mut s = Speeds::default();
        for i in 0..70 {
            s.push(i, i * 2);
        }
        assert_eq!((s.download.len(), s.upload.len()), (60, 60));
        assert_eq!((s.download[0], s.upload[59]), (10, 138));
    }
}

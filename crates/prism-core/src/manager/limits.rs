//! The speed limit in force: the user's own, lowered by the automatic slowdown.

use super::Core;
use crate::autolimit::{self, AutoLimit, Headroom, lower};
use crate::events::CoreEvent;
use std::collections::HashSet;
use std::time::{Duration, Instant};

impl Core {
    /// The automatic limit in force now, for a window that opens later.
    pub fn auto_limit(&self) -> Option<AutoLimit> {
        self.0.auto_limit.lock().clone()
    }

    /// Gives every download the limit in force: the lower of the user's and the automatic one.
    pub(crate) fn push_speed_limit(&self) {
        let d = self.settings().downloads;
        let own = if d.speed_limiter_enabled {
            d.speed_limit
        } else {
            0
        };
        let limit = lower(own, self.auto_limit().map_or(0, |l| l.limit));
        let engine = self.0.engine.global_limiter();
        // Setting a rate restarts the limiter's count: only when it changes.
        if engine.rate() != limit {
            engine.set_rate(limit);
        }
        if let Some(t) = self.0.torrent.get() {
            t.set_limits(
                limit,
                lower(limit, self.settings().connection.torrent_upload_limit),
            );
        }
    }

    fn set_auto_limit(&self, limit: Option<AutoLimit>) {
        {
            let mut now = self.0.auto_limit.lock();
            if *now == limit {
                return;
            }
            *now = limit.clone();
        }
        match &limit {
            Some(l) => tracing::info!(
                "automatic slowdown: {} bytes/s ({})",
                l.limit,
                l.app
                    .as_deref()
                    .unwrap_or("leaving part of the connection free")
            ),
            None => tracing::info!("automatic slowdown: over"),
        }
        self.push_speed_limit();
        self.emit(CoreEvent::AutoLimit(limit));
    }

    /// Looks once a second whether downloads should slow down by themselves.
    pub(crate) fn spawn_auto_limit(&self) {
        let core = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut headroom = Headroom::default();
            let mut known: HashSet<String> = HashSet::new();
            let mut app: Option<String> = None;
            let mut looked: Option<Instant> = None;
            loop {
                tick.tick().await;
                let d = core.settings().downloads;
                let (running, speed) = core.running_speed();
                let new_download = running.iter().any(|id| !known.contains(id));
                let idle = running.is_empty() && !core.is_sharing();
                known = running;
                if idle || !(d.slow_for_apps || d.leave_room) {
                    headroom.pause();
                    looked = None;
                    core.set_auto_limit(None);
                    continue;
                }
                if !d.slow_for_apps {
                    app = None;
                    looked = None;
                } else if looked.is_none_or(|t| t.elapsed() >= Duration::from_secs(5)) {
                    let programs = tokio::task::spawn_blocking(autolimit::running_programs)
                        .await
                        .unwrap_or_default();
                    app = autolimit::running_app(&d.slow_apps, &programs);
                    looked = Some(Instant::now());
                }
                if let Some(app) = &app {
                    headroom.pause();
                    core.set_auto_limit(Some(AutoLimit {
                        limit: d.slow_apps_limit.max(1024),
                        app: Some(app.clone()),
                    }));
                    continue;
                }
                // Behind the user's own limit the connection's speed can't be seen, and that
                // limit already leaves the rest free.
                if !d.leave_room || d.speed_limiter_enabled || known.is_empty() {
                    headroom.pause();
                    core.set_auto_limit(None);
                    continue;
                }
                let limit =
                    headroom.tick(Instant::now(), speed, new_download, d.leave_room_percent);
                core.set_auto_limit((limit > 0).then_some(AutoLimit { limit, app: None }));
            }
        });
    }

    /// The downloads running now and their speed together.
    pub(super) fn running_speed(&self) -> (HashSet<String>, u64) {
        let st = self.0.state.lock();
        let speed = st
            .jobs
            .iter()
            .filter_map(|(id, job)| Some(job.progress(st.items.get(id)?).speed))
            .sum();
        (st.jobs.keys().cloned().collect(), speed)
    }
}

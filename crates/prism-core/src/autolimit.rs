//! Automatic slowdown: a speed limit that comes and goes by itself (Settings › Speed & queues).
//!
//! Two reasons for one: a program from the user's list is running (a video player, a call), or
//! part of the connection is to stay free. For the second, Prism has to know how fast the
//! connection is: it lets downloads run at full speed for a few seconds, remembers the best speed
//! seen, and then keeps to a share of it. `manager::limits` feeds this and applies the result.

use serde::Serialize;
use std::time::{Duration, Instant};

/// Why downloads are slowed down now, and to what.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AutoLimit {
    /// Bytes per second.
    pub limit: u64,
    /// The running program that asked for it; `None`: to leave part of the connection free.
    pub app: Option<String>,
}

/// How long downloads run at full speed to learn what the connection can do.
const MEASURE: Duration = Duration::from_secs(8);
/// Connections open and speed up first: that part of [`MEASURE`] doesn't count.
const WARM_UP: Duration = Duration::from_secs(3);
/// Measured again after this long, as a connection's speed changes over a day.
const MEASURE_EVERY: Duration = Duration::from_secs(10 * 60);
/// The best speed seen counts for this long, so one slow server doesn't make the connection
/// look slow.
const BEST_KEPT: Duration = Duration::from_secs(60 * 60);
/// Below this nothing was really measured (a stalled download): no limit from it.
const SLOWEST: u64 = 128 * 1024;

/// Learns the connection's speed and says which limit leaves part of it free.
#[derive(Debug, Default)]
pub struct Headroom {
    measuring: Option<Measuring>,
    measured_at: Option<Instant>,
    best: Option<(u64, Instant)>,
}

#[derive(Debug)]
struct Measuring {
    since: Instant,
    /// Total speed readings after the warm-up.
    readings: Vec<u64>,
}

impl Headroom {
    /// Forgets a measurement under way (nothing downloads, or another limit holds it back).
    pub fn pause(&mut self) {
        self.measuring = None;
        self.measured_at = None;
    }

    /// Takes the downloads' total speed now, about once a second, and gives the limit to keep to
    /// (0 = none). `new_download`: one started since the last call; it may be able to go
    /// faster than those before it, so the connection is measured again.
    pub fn tick(&mut self, now: Instant, speed: u64, new_download: bool, percent: u32) -> u64 {
        if self.best.is_some_and(|(_, at)| now - at > BEST_KEPT) {
            self.best = None;
            self.measured_at = None;
        }
        let due = self.measured_at.is_none_or(|t| now - t >= MEASURE_EVERY);
        if new_download || (due && self.measuring.is_none()) {
            self.measuring = Some(Measuring {
                since: now,
                readings: Vec::new(),
            });
        }
        if let Some(m) = &mut self.measuring {
            let running = now - m.since;
            if running < MEASURE {
                if running >= WARM_UP {
                    m.readings.push(speed);
                }
                return 0;
            }
            m.readings.push(speed);
            let seen = m.readings.iter().sum::<u64>() / m.readings.len() as u64;
            self.measuring = None;
            self.measured_at = Some(now);
            if self.best.is_none_or(|(b, _)| seen >= b) {
                self.best = Some((seen, now));
            }
        }
        match self.best {
            Some((best, _)) if best >= SLOWEST => best / 100 * u64::from(percent.clamp(10, 95)),
            _ => 0,
        }
    }
}

/// The first program of `wanted` that is among the `running` ones. Names are compared without
/// case, and `vlc` means `vlc.exe` too.
pub fn running_app(wanted: &[String], running: &[String]) -> Option<String> {
    let bare = |s: &str| {
        let s = s.trim().to_lowercase();
        s.strip_suffix(".exe").map(str::to_string).unwrap_or(s)
    };
    let running: std::collections::HashSet<String> = running.iter().map(|r| bare(r)).collect();
    wanted
        .iter()
        .find(|w| !bare(w).is_empty() && running.contains(&bare(w)))
        .map(|w| w.trim().to_string())
}

/// The lower of two limits, where 0 means none.
pub fn lower(a: u64, b: u64) -> u64 {
    match (a, b) {
        (0, x) | (x, 0) => x,
        (a, b) => a.min(b),
    }
}

/// The file names of the programs running now.
#[cfg(windows)]
pub fn running_programs() -> Vec<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    let mut names = Vec::new();
    // SAFETY: the snapshot handle is checked and closed; the entry is a plain C struct whose
    // `dwSize` is set as the API asks, and its name is read up to its terminating zero.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return names;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            let name = &entry.szExeFile;
            let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            names.push(String::from_utf16_lossy(&name[..end]));
            more = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    names
}

#[cfg(not(windows))]
pub fn running_programs() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    /// Runs `secs` one-second ticks at `speed` and returns the limits given.
    fn run(
        h: &mut Headroom,
        now: &mut Instant,
        secs: u64,
        speed: u64,
        first_new: bool,
    ) -> Vec<u64> {
        (0..secs)
            .map(|i| {
                *now += Duration::from_secs(1);
                h.tick(*now, speed, first_new && i == 0, 80)
            })
            .collect()
    }

    #[test]
    fn a_share_of_the_measured_speed_is_kept() {
        let (mut h, mut now) = (Headroom::default(), Instant::now());
        let limits = run(&mut h, &mut now, 20, 10 * MIB, true);
        assert_eq!(limits[0], 0, "full speed while measuring");
        let limit = *limits.last().unwrap();
        assert!((8 * MIB - 1024..=8 * MIB).contains(&limit), "{limit}");
        // Held to the limit, the speed is no news about the connection: it doesn't sink further.
        let later = run(&mut h, &mut now, 300, limit, false);
        assert!(later.iter().all(|l| *l == limit));
    }

    #[test]
    fn a_slow_server_does_not_make_the_connection_look_slow() {
        let (mut h, mut now) = (Headroom::default(), Instant::now());
        run(&mut h, &mut now, 20, 10 * MIB, true);
        let slow = run(&mut h, &mut now, 20, MIB, true);
        assert_eq!(slow[0], 0, "a new download is measured");
        assert!(
            *slow.last().unwrap() > 7 * MIB,
            "the best speed still counts"
        );
        // A faster one raises it.
        let fast = run(&mut h, &mut now, 20, 20 * MIB, true);
        assert!(*fast.last().unwrap() > 15 * MIB);
    }

    #[test]
    fn nothing_measured_means_no_limit() {
        let (mut h, mut now) = (Headroom::default(), Instant::now());
        assert!(
            run(&mut h, &mut now, 30, 1000, true)
                .iter()
                .all(|l| *l == 0)
        );
    }

    #[test]
    fn programs_are_found_by_name() {
        let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let running = list(&["System", "VLC.exe", "chrome.exe"]);
        assert_eq!(
            running_app(&list(&["mpv.exe", "vlc"]), &running).as_deref(),
            Some("vlc")
        );
        assert_eq!(running_app(&list(&["mpv.exe", " "]), &running), None);
        assert_eq!((lower(0, 5), lower(5, 0), lower(7, 5)), (5, 5, 5));
    }

    #[cfg(windows)]
    #[test]
    fn this_program_is_among_the_running_ones() {
        let me = std::env::current_exe().unwrap();
        let me = me.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(
            running_app(std::slice::from_ref(&me), &running_programs()),
            Some(me)
        );
    }
}

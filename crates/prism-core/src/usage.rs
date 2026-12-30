//! What Prism Relay takes of this computer (Settings › Resource usage): memory and processor time
//! of the app with its windows, tools and the browser's helper, and the speeds of its transfers.
//! Kept as one row an hour, on this computer only.

use crate::model::now_ms;
use chrono::{Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Instant;

/// One process: the running total of its processor time, and its memory.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reading {
    pub pid: u32,
    /// When it started, so that a reused `pid` isn't taken for the same process.
    pub started: u64,
    pub name: String,
    /// Bytes only this process uses, as in Task Manager.
    pub memory: u64,
    /// Processor time so far, in 100 ns.
    pub cpu_time: u64,
}

/// What the processes with one name take together.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProgramUse {
    pub name: String,
    pub count: u32,
    pub memory: u64,
    pub cpu: f64,
}

/// What the app takes now.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsageNow {
    /// ms since 1970; 0 before the first look.
    pub at: i64,
    pub memory: u64,
    /// Percent of the whole computer, all its processors together, as in Task Manager.
    pub cpu: f64,
    pub programs: Vec<ProgramUse>,
    /// Bytes per second.
    pub download: u64,
    pub upload: u64,
}

/// One hour, as it is stored. Averages are kept as sums over the seconds measured.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Hour {
    /// `2026-12-29T14`, on this computer's clock.
    pub hour: String,
    pub secs: f64,
    pub memory: f64,
    pub memory_peak: u64,
    pub memory_peak_at: i64,
    pub cpu: f64,
    pub cpu_peak: f64,
    pub cpu_peak_at: i64,
    pub download: f64,
    pub download_peak: u64,
    pub upload: f64,
    pub upload_peak: u64,
}

/// How [`UsageHistory`] groups the hours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UsageBy {
    Hour,
    #[default]
    Day,
    Month,
}

impl UsageBy {
    /// How much of `2026-12-29T14` names the group.
    pub fn key_len(self) -> u32 {
        match self {
            Self::Hour => 13,
            Self::Day => 10,
            Self::Month => 7,
        }
    }
}

/// Averages and peaks of an hour, a day, a month or the whole range.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsagePoint {
    /// `2026-12-29T14`, `2026-12-29` or `2026-12`; empty for the whole range.
    pub key: String,
    /// How long the app ran, in seconds.
    pub secs: f64,
    pub memory: f64,
    pub memory_peak: u64,
    pub memory_peak_at: i64,
    pub cpu: f64,
    pub cpu_peak: f64,
    pub cpu_peak_at: i64,
    /// Bytes per second, averaged over the time the app ran.
    pub download: f64,
    pub download_peak: u64,
    pub upload: f64,
    pub upload_peak: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsageHistory {
    pub points: Vec<UsagePoint>,
    pub total: UsagePoint,
    /// The first day there is anything from.
    pub since: Option<String>,
}

/// Whether `s` is a day as the history wants it (`2026-12-29`).
pub fn is_day(s: &str) -> bool {
    s.len() == 10 && NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

pub(crate) fn hour_of(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .earliest()
        .map(|t| t.format("%Y-%m-%dT%H").to_string())
        .unwrap_or_default()
}

/// A longer gap between two looks (the computer slept) isn't time the app was measured.
const LONGEST_GAP: f64 = 60.0;

/// Each process's processor time so far, by its number and start time.
type CpuTimes = HashMap<(u32, u64), u64>;

/// Turns readings into percentages and hours.
#[derive(Debug, Default)]
pub struct Meter {
    before: Option<(Instant, CpuTimes)>,
    hour: Hour,
    /// Hours that are over but not stored yet.
    done: Vec<Hour>,
    last: UsageNow,
}

impl Meter {
    pub fn last(&self) -> &UsageNow {
        &self.last
    }

    /// Whether the last look is too fresh for another: over a moment, percentages say nothing.
    pub fn is_fresh(&self, now: Instant) -> bool {
        self.before
            .as_ref()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at).as_millis() < 900)
    }

    /// Takes in the app's processes, read at `now`, on a computer with `cores` processors.
    pub fn processes(&mut self, readings: &[Reading], now: Instant, at: i64, cores: usize) {
        let secs = self.before.as_ref().map_or(0.0, |(t, _)| {
            now.saturating_duration_since(*t).as_secs_f64()
        });
        let old = self.before.take().map(|(_, m)| m).unwrap_or_default();
        let mut programs: Vec<ProgramUse> = Vec::new();
        for r in readings {
            // One that started since the last look used all its time since then.
            let used = r
                .cpu_time
                .saturating_sub(old.get(&(r.pid, r.started)).copied().unwrap_or(0));
            let cpu = if secs > 0.0 {
                (used as f64 / 1e7 / secs / cores.max(1) as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            let i = programs
                .iter()
                .position(|p| p.name == r.name)
                .unwrap_or_else(|| {
                    programs.push(ProgramUse {
                        name: r.name.clone(),
                        ..Default::default()
                    });
                    programs.len() - 1
                });
            let p = &mut programs[i];
            p.count += 1;
            p.memory += r.memory;
            p.cpu += cpu;
        }
        programs.sort_by_key(|p| std::cmp::Reverse(p.memory));
        self.last.at = at;
        self.last.memory = programs.iter().map(|p| p.memory).sum();
        self.last.cpu = programs.iter().map(|p| p.cpu).sum::<f64>().min(100.0);
        self.last.programs = programs;
        self.before = Some((
            now,
            readings
                .iter()
                .map(|r| ((r.pid, r.started), r.cpu_time))
                .collect(),
        ));
        if secs <= 0.0 || secs > LONGEST_GAP || readings.is_empty() {
            return;
        }
        self.turn(at);
        let (h, l) = (&mut self.hour, &self.last);
        h.secs += secs;
        h.memory += l.memory as f64 * secs;
        h.cpu += l.cpu * secs;
        if l.memory > h.memory_peak {
            (h.memory_peak, h.memory_peak_at) = (l.memory, at);
        }
        if l.cpu > h.cpu_peak {
            (h.cpu_peak, h.cpu_peak_at) = (l.cpu, at);
        }
    }

    /// Takes in what is transferred now; called once a second.
    pub fn speeds(&mut self, download: u64, upload: u64, at: i64) {
        (self.last.download, self.last.upload) = (download, upload);
        if download == 0 && upload == 0 {
            return;
        }
        self.turn(at);
        let h = &mut self.hour;
        h.download += download as f64;
        h.upload += upload as f64;
        h.download_peak = h.download_peak.max(download);
        h.upload_peak = h.upload_peak.max(upload);
    }

    /// Begins a new hour when the clock says so.
    fn turn(&mut self, at: i64) {
        let hour = hour_of(at);
        if self.hour.hour != hour {
            let over = std::mem::replace(
                &mut self.hour,
                Hour {
                    hour,
                    ..Default::default()
                },
            );
            if !over.hour.is_empty() {
                self.done.push(over);
            }
        }
    }

    /// What was measured since the last call, to be added to the stored hours.
    pub fn take(&mut self) -> Vec<Hour> {
        self.turn(now_ms());
        let hour = self.hour.hour.clone();
        let now = std::mem::replace(
            &mut self.hour,
            Hour {
                hour,
                ..Default::default()
            },
        );
        let mut all = std::mem::take(&mut self.done);
        all.push(now);
        all.retain(|h| h.secs > 0.0 || h.download > 0.0 || h.upload > 0.0);
        all
    }
}

/// The app's processes: this one, everything it started (the windows' WebView2, yt-dlp, ffmpeg),
/// and the helper that the browser starts for the extension.
#[cfg(windows)]
pub fn app_processes() -> Vec<Reading> {
    use std::collections::HashSet;
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let mut all: Vec<(u32, u32, String)> = Vec::new();
    // SAFETY: the snapshot handle is checked and closed; the entry is a plain C struct whose
    // `dwSize` is set as the API asks, and its name is read up to its terminating zero.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            let name = &entry.szExeFile;
            let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            all.push((
                entry.th32ProcessID,
                entry.th32ParentProcessID,
                String::from_utf16_lossy(&name[..end]),
            ));
            more = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }

    let ticks = |t: &FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    let read = |pid: u32, name: &str| -> Option<Reading> {
        // SAFETY: the handle is checked and closed; every out structure is a plain C struct of the
        // size that is passed along. Before Windows 10 22H2 the longer counters are refused, and
        // the shorter ones start with the same fields.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut times: [FILETIME; 4] = std::mem::zeroed();
            let [created, exited, kernel, user] = &mut times;
            let timed = GetProcessTimes(process, created, exited, kernel, user) != 0;
            let mut m: PROCESS_MEMORY_COUNTERS_EX2 = std::mem::zeroed();
            let p = (&raw mut m).cast::<PROCESS_MEMORY_COUNTERS>();
            let long = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
            let short = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let memory = if K32GetProcessMemoryInfo(process, p, long) != 0 {
                m.PrivateWorkingSetSize as u64
            } else if K32GetProcessMemoryInfo(process, p, short) != 0 {
                m.WorkingSetSize.min(m.PrivateUsage) as u64
            } else {
                0
            };
            CloseHandle(process);
            timed.then(|| Reading {
                pid,
                started: ticks(&times[0]),
                name: name.to_string(),
                memory,
                cpu_time: ticks(&times[2]) + ticks(&times[3]),
            })
        }
    };

    let mut found: Vec<Reading> = Vec::new();
    let mut seen: HashSet<u32> = HashSet::new();
    let me = std::process::id();
    for (pid, _, name) in &all {
        let helper = name.eq_ignore_ascii_case("prism-native-host.exe");
        if (*pid == me || helper)
            && let Some(r) = read(*pid, name)
        {
            seen.insert(*pid);
            found.push(r);
        }
    }
    // What those started, and what that started in turn.
    let mut i = 0;
    while i < found.len() {
        let (parent, since) = (found[i].pid, found[i].started);
        i += 1;
        for (pid, of, name) in &all {
            // A process older than its parent only has the number of one that is gone.
            if *of == parent
                && !seen.contains(pid)
                && let Some(r) = read(*pid, name)
                && r.started >= since
            {
                seen.insert(*pid);
                found.push(r);
            }
        }
    }
    found
}

#[cfg(not(windows))]
pub fn app_processes() -> Vec<Reading> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const MIB: u64 = 1024 * 1024;

    fn reading(pid: u32, name: &str, memory: u64, cpu_time: u64) -> Reading {
        Reading {
            pid,
            started: 1,
            name: name.into(),
            memory,
            cpu_time,
        }
    }

    #[test]
    fn percentages_are_of_the_whole_computer() {
        let (mut m, t, at) = (Meter::default(), Instant::now(), now_ms());
        m.processes(&[reading(1, "a.exe", 10 * MIB, 5_000_000)], t, at, 4);
        assert_eq!(m.last().cpu, 0.0, "nothing to compare with yet");
        assert_eq!(m.last().memory, 10 * MIB);
        assert!(m.is_fresh(t));
        // Two seconds of processor time in two seconds: one of four processors.
        let t = t + Duration::from_secs(2);
        let now = [
            reading(1, "a.exe", 12 * MIB, 15_000_000),
            reading(2, "b.exe", 30 * MIB, 5_000_000),
            reading(3, "b.exe", 30 * MIB, 5_000_000),
        ];
        m.processes(&now, t, at, 4);
        assert!((m.last().cpu - 25.0).abs() < 0.01, "{}", m.last().cpu);
        assert_eq!(m.last().memory, 72 * MIB);
        assert_eq!(m.last().programs[0].name, "b.exe");
        assert_eq!(m.last().programs[0].count, 2);
    }

    #[test]
    fn hours_hold_averages_and_peaks() {
        let (mut m, mut t, at) = (Meter::default(), Instant::now(), now_ms());
        m.processes(&[reading(1, "a", 100, 0)], t, at, 1);
        for (memory, cpu_time) in [(100, 10_000_000), (300, 10_000_000)] {
            t += Duration::from_secs(10);
            m.processes(&[reading(1, "a", memory, cpu_time)], t, at, 1);
        }
        m.speeds(1000, 50, at);
        m.speeds(3000, 0, at);
        // After a night asleep: no time measured.
        t += Duration::from_secs(8 * 3600);
        m.processes(&[reading(1, "a", 900, 10_000_000)], t, at, 1);
        let hours = m.take();
        let h = &hours[hours.len() - 1];
        assert_eq!(
            (h.secs, h.memory / h.secs, h.memory_peak),
            (20.0, 200.0, 300)
        );
        assert!((h.cpu / h.secs - 5.0).abs() < 0.01 && (h.cpu_peak - 10.0).abs() < 0.01);
        assert_eq!(
            (h.download, h.download_peak, h.upload_peak),
            (4000.0, 3000, 50)
        );
        assert!(m.take().is_empty(), "each measurement is given once");
    }

    #[test]
    fn days_are_checked() {
        assert!(is_day("2026-12-29"));
        for bad in ["2026-13-01", "2026-1-1", "", "2026-12-29T10"] {
            assert!(!is_day(bad), "{bad}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn this_process_is_measured() {
        let me = std::process::id();
        let all = app_processes();
        let r = all.iter().find(|r| r.pid == me).expect("this process");
        assert!(r.memory > 100 * 1024 && r.started > 0, "{r:?}");
    }
}

//! Counts what goes through the relay, and what the whole-device tunnel carries around it, for the
//! statistics. Only amounts: no address but the relay's own.

use std::sync::{Mutex, PoisonError};

/// Whose bytes they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carried {
    /// A download from a link.
    Link,
    /// A torrent's peers, through the tunnel.
    Torrent,
    /// The whole-device tunnel, through the relay.
    Device,
    /// The whole-device tunnel, directly because the relay can't connect there.
    Around,
}

/// What went one way since the last [`take_traffic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// Whose bytes they are.
    pub what: Carried,
    /// The relay's host; empty for [`Carried::Around`].
    pub host: String,
    /// Bytes that came in.
    pub received: u64,
    /// Bytes that went out.
    pub sent: u64,
    /// Requests the Worker answered.
    pub requests: u64,
}

static MOVED: Mutex<Vec<Moved>> = Mutex::new(Vec::new());

pub(crate) fn moved(what: Carried, host: &str, received: u64, sent: u64, requests: u64) {
    let mut all = MOVED.lock().unwrap_or_else(PoisonError::into_inner);
    // A handful at most, so that no name is copied for each piece of data.
    let i = all
        .iter()
        .position(|m| m.what == what && m.host == host)
        .unwrap_or_else(|| {
            all.push(Moved {
                what,
                host: host.to_string(),
                received: 0,
                sent: 0,
                requests: 0,
            });
            all.len() - 1
        });
    let m = &mut all[i];
    m.received += received;
    m.sent += sent;
    m.requests += requests;
}

/// Everything counted since the last call.
pub fn take_traffic() -> Vec<Moved> {
    std::mem::take(&mut *MOVED.lock().unwrap_or_else(PoisonError::into_inner))
}

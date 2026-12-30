//! When the relay last sent anything, for its status: while torrents or downloads fill the
//! connection, a question to it can go unanswered for many seconds although it works.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The relay's host name, and when bytes last came from it.
static RELAY: Mutex<Option<(String, Option<Instant>)>> = Mutex::new(None);

/// How long ago downloads or torrents last got bytes from the relay at `host`. Listening starts
/// with the first question about a host.
pub fn relay_heard(host: &str) -> Option<Duration> {
    let mut relay = RELAY.lock().unwrap_or_else(|e| e.into_inner());
    match &*relay {
        Some((h, at)) if h == host => at.map(|t| t.elapsed()),
        _ => {
            *relay = Some((host.to_string(), None));
            None
        }
    }
}

/// Bytes came from `host`, which may be any server.
pub(crate) fn heard_from(host: &str) {
    let mut relay = RELAY.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((h, at)) = &mut *relay
        && h == host
    {
        *at = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_relay_counts() {
        heard_from("relay.test");
        assert_eq!(relay_heard("relay.test"), None);
        heard_from("files.test");
        assert_eq!(relay_heard("relay.test"), None);
        heard_from("relay.test");
        assert!(relay_heard("relay.test").is_some());
        // Another relay starts over.
        assert_eq!(relay_heard("other.test"), None);
        assert_eq!(relay_heard("relay.test"), None);
    }
}

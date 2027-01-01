//! Asking the Worker whether it answers and takes the key, as the Windows app does.

use std::time::{Duration, Instant};

use prism_engine::{
    DownloadRequest, EngineConfig, EngineError, SmallResponse, Url, fetch_small, placement_colo,
};
use serde::Serialize;

/// What the Worker said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RelayState {
    /// It answers and takes the key.
    Ok,
    /// It answers, but the key is wrong.
    Key,
    /// Something answers that isn't a working relay.
    Error,
    /// No answer.
    Unreachable,
    /// The address isn't one.
    Address,
}

/// The result of [`check`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayCheck {
    /// What it said.
    pub state: RelayState,
    /// How long the answer took, connecting included.
    pub ping_ms: Option<u64>,
    /// The Cloudflare data centre that answered.
    pub colo: Option<String>,
    /// Details of an error.
    pub error: Option<String>,
}

fn bad(state: RelayState, error: Option<String>) -> RelayCheck {
    RelayCheck {
        state,
        ping_ms: None,
        colo: None,
        error,
    }
}

/// Asks with the key but without a link, which every version of the Worker answers the same.
pub(crate) async fn check(cfg: &EngineConfig, url: &str, key: &str) -> RelayCheck {
    let url = match Url::parse(url.trim()) {
        Ok(u) if matches!(u.scheme(), "http" | "https") && u.host_str().is_some() => u,
        _ => return bad(RelayState::Address, None),
    };
    let mut req = DownloadRequest::new(url.clone(), "");
    if !key.trim().is_empty() {
        req.headers.push(("x-proxy-key".into(), key.trim().into()));
    }
    tracing::info!(
        "connection: asking the relay at {} whether it answers",
        url.host_str().unwrap_or_default()
    );
    let cfg = EngineConfig {
        connect_timeout: Duration::from_secs(8),
        read_timeout: Duration::from_secs(8),
        ..cfg.clone()
    };
    let began = Instant::now();
    match fetch_small(&cfg, &req, 64 * 1024).await {
        Ok(r) => {
            let (state, error) = verdict(&r);
            RelayCheck {
                state,
                ping_ms: Some(began.elapsed().as_millis().max(1) as u64),
                colo: colo_of(&r),
                error,
            }
        }
        // A key with characters no header can hold.
        Err(e @ EngineError::InvalidUrl { .. }) => bad(RelayState::Key, Some(e.to_string())),
        Err(e) => bad(RelayState::Unreachable, Some(e.to_string())),
    }
}

/// Asks several Workers at once, such as the regions'. The answers are in the same order.
pub(crate) async fn check_all(cfg: &EngineConfig, urls: Vec<String>, key: &str) -> Vec<RelayCheck> {
    let running: Vec<_> = urls
        .into_iter()
        .map(|url| {
            let (cfg, key) = (cfg.clone(), key.to_owned());
            tokio::spawn(async move { check(&cfg, &url, &key).await })
        })
        .collect();
    let mut all = Vec::new();
    for r in running {
        all.push(
            r.await
                .unwrap_or_else(|e| bad(RelayState::Error, Some(e.to_string()))),
        );
    }
    all
}

fn verdict(r: &SmallResponse) -> (RelayState, Option<String>) {
    match (r.status, r.header("x-relay-error")) {
        (_, Some("key")) => (RelayState::Key, None),
        (400, None) if String::from_utf8_lossy(&r.bytes).contains("?url=") => {
            (RelayState::Ok, None)
        }
        (_, Some(e)) => (RelayState::Error, Some(e.to_string())),
        (status, None) => (RelayState::Error, Some(format!("HTTP {status}"))),
    }
}

/// A region's data centre, else the one that was reached (`cf-ray: 8f2c1a-BOM`).
fn colo_of(r: &SmallResponse) -> Option<String> {
    if let Some(colo) = placement_colo(&r.headers) {
        return Some(colo);
    }
    let code = r.header("cf-ray")?.rsplit_once('-')?.1.trim();
    (code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())).then(|| code.to_string())
}

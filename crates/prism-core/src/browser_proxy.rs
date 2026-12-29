//! Sends the browser through the V2Ray engine (Settings › V2Ray › Browser too).
//!
//! Windows gets the address of a proxy script (PAC) that this app serves, not a fixed proxy: when
//! the app or the engine is gone, even after a crash, browsers can't load the script or
//! reach its proxy and connect directly, instead of losing the internet.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// What to put back: kept in a file, so that the next start can after a crash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Saved {
    /// The script's address that was set.
    url: String,
    /// The one from before, if there was one.
    before: Option<String>,
}

pub struct BrowserProxy {
    file: PathBuf,
    serving: Option<Serving>,
}

struct Serving {
    script: String,
    task: tokio::task::JoinHandle<()>,
}

impl BrowserProxy {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            file: data_dir.join("browser-proxy.json"),
            serving: None,
        }
    }

    /// Points the browser at the proxy on `port`, except for the sites in `direct`.
    pub fn on(&mut self, port: u16, direct: &[String]) -> std::io::Result<()> {
        let script = script(port, direct);
        if self.serving.as_ref().is_some_and(|s| s.script == script) {
            return Ok(());
        }
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        // Another port each time, so that browsers read the changed script.
        let url = format!("http://{}/proxy.pac", listener.local_addr()?);
        let listener = tokio::net::TcpListener::from_std(listener)?;
        let saved = Saved {
            before: before(windows::read(), self.saved()),
            url: url.clone(),
        };
        std::fs::write(&self.file, serde_json::to_vec(&saved)?)?;
        windows::write(Some(&url))?;
        if let Some(old) = self.serving.take() {
            old.task.abort();
        }
        let task = tokio::spawn(serve(listener, script.clone()));
        self.serving = Some(Serving { script, task });
        tracing::info!("the browser goes through V2Ray");
        Ok(())
    }

    /// Puts back what Windows used before. Does nothing when nothing was changed.
    pub fn off(&mut self) {
        if let Some(s) = self.serving.take() {
            s.task.abort();
        }
        let Some(saved) = self.saved() else { return };
        // Changed by someone else since: theirs stays.
        if windows::read().as_deref() == Some(&saved.url)
            && let Err(e) = windows::write(saved.before.as_deref())
        {
            tracing::warn!("the browser's proxy setting couldn't be put back: {e}");
            return;
        }
        let _ = std::fs::remove_file(&self.file);
        tracing::info!("the browser no longer goes through V2Ray");
    }

    fn saved(&self) -> Option<Saved> {
        serde_json::from_slice(&std::fs::read(&self.file).ok()?).ok()
    }
}

/// What was set before this app changed it: not its own script from the last time.
fn before(current: Option<String>, saved: Option<Saved>) -> Option<String> {
    match saved {
        Some(s) if current.as_deref() == Some(&s.url) => s.before,
        _ => current,
    }
}

fn script(port: u16, direct: &[String]) -> String {
    let direct: Vec<String> = direct
        .iter()
        .map(|d| d.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|d| !d.is_empty())
        .collect();
    let direct = serde_json::to_string(&direct).unwrap_or_else(|_| "[]".into());
    format!(
        r#"function FindProxyForURL(url, host) {{
  host = host.toLowerCase();
  if (isPlainHostName(host) || host.indexOf(":") >= 0) return "DIRECT";
  if (/^\d+\.\d+\.\d+\.\d+$/.test(host) && /^(0|10|127|169\.254|192\.168|172\.(1[6-9]|2\d|3[01]))\./.test(host)) return "DIRECT";
  var direct = {direct};
  for (var i = 0; i < direct.length; i++) {{
    if (host === direct[i] || shExpMatch(host, direct[i]) || shExpMatch(host, "*." + direct[i])) return "DIRECT";
  }}
  return "PROXY 127.0.0.1:{port}; DIRECT";
}}
"#
    )
}

/// Answers every request with the script.
async fn serve(listener: tokio::net::TcpListener, script: String) {
    let answer = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{script}",
        script.len()
    );
    loop {
        let Ok((mut c, _)) = listener.accept().await else {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            continue;
        };
        let answer = answer.clone();
        tokio::spawn(async move {
            let mut request = [0u8; 4096];
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                let _ = c.read(&mut request).await;
                let _ = c.write_all(answer.as_bytes()).await;
                let _ = c.shutdown().await;
            })
            .await;
        });
    }
}

/// The user's "Use setup script" address in Windows' proxy settings.
#[cfg(windows)]
mod windows {
    use windows_sys::Win32::Networking::WinInet::{
        INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED, InternetSetOptionW,
    };
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    const VALUE: &str = "AutoConfigURL";

    pub fn read() -> Option<String> {
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(KEY).ok()?;
        key.get_value::<String, _>(VALUE)
            .ok()
            .filter(|v| !v.is_empty())
    }

    pub fn write(url: Option<&str>) -> std::io::Result<()> {
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(KEY, KEY_SET_VALUE)?;
        match url {
            Some(u) => key.set_value(VALUE, &u)?,
            None => match key.delete_value(VALUE) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            },
        }
        // SAFETY: both options take no buffer; they tell running programs to look again.
        unsafe {
            for option in [INTERNET_OPTION_SETTINGS_CHANGED, INTERNET_OPTION_REFRESH] {
                InternetSetOptionW(std::ptr::null(), option, std::ptr::null(), 0);
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod windows {
    pub fn read() -> Option<String> {
        None
    }

    pub fn write(_: Option<&str>) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_set_before_is_kept() {
        let own = Saved {
            url: "http://127.0.0.1:5000/proxy.pac".into(),
            before: Some("http://work/proxy.pac".into()),
        };
        // After a crash the setting is still this app's.
        assert_eq!(before(Some(own.url.clone()), Some(own.clone())), own.before);
        assert_eq!(
            before(Some("http://new/p".into()), Some(own)).as_deref(),
            Some("http://new/p")
        );
        assert_eq!(before(None, None), None);
    }

    #[test]
    fn the_script_names_the_proxy_and_the_direct_sites() {
        let s = script(10818, &[" .Bank.example ".into(), String::new()]);
        assert!(
            s.contains(r#"return "PROXY 127.0.0.1:10818; DIRECT";"#),
            "{s}"
        );
        assert!(s.contains(r#"var direct = ["bank.example"];"#), "{s}");
    }

    #[test]
    fn nothing_is_touched_when_it_was_never_on() {
        let dir = tempfile::tempdir().unwrap();
        BrowserProxy::new(dir.path()).off();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

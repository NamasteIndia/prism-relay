//! Browser integration: native messaging host registration and status.

use prism_native_host::registration::{self, Browser, Locations, RegisterOptions};
use std::path::{Component, Path, PathBuf, Prefix};
use tauri::{AppHandle, Manager};

const MANIFEST: &str = "manifest.json";

/// The host executable shipped next to the app binary.
pub fn bundled_host_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let name = if cfg!(windows) {
        "prism-native-host.exe"
    } else {
        "prism-native-host"
    };
    exe.parent()
        .map(|d| d.join(name))
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Host path that browsers should launch.
pub fn host_path() -> PathBuf {
    // Microsoft Store install: the alias keeps its path when the Store updates the package.
    if let Some(alias) = crate::packaged::host_alias() {
        return alias;
    }
    bundled_host_path()
}

/// Whether the host is there. An app execution alias (Store installs) is a reparse point that
/// `exists()` can't follow, so it counts when the link itself is present.
fn host_present(host: &std::path::Path) -> bool {
    host.exists() || std::fs::symlink_metadata(host).is_ok()
}

/// Where registration writes and checks. A Store install keeps the browsers' manifests in its
/// LocalCache folder (see `packaged::native_messaging_dir`); other builds use the defaults.
fn locations() -> Locations {
    Locations {
        manifest_dir: crate::packaged::native_messaging_dir(),
        ..Locations::default()
    }
}

/// Register the host for every supported browser (idempotent).
pub fn register() -> Result<serde_json::Value, String> {
    let host = host_path();
    if !host_present(&host) {
        return Err(format!("Native host not found at {}", host.display()));
    }
    let opts = RegisterOptions {
        locations: locations(),
        ..RegisterOptions::new(&host)
    };
    registration::register(&opts).map_err(|e| e.to_string())?;
    Ok(status())
}

pub fn status() -> serde_json::Value {
    let host = host_path();
    let browsers = registration::status(&Browser::ALL, &host, &locations());
    serde_json::json!({
        "hostExists": host_present(&host),
        "hostPath": host,
        "browsers": browsers,
        "extensionId": prism_native_host::CHROME_EXTENSION_ID,
        "firefoxExtensionId": prism_native_host::FIREFOX_EXTENSION_ID,
    })
}

/// Folder with the unpacked extension builds (for "Load unpacked" instructions).
pub fn extension_dir(app: &AppHandle) -> Option<PathBuf> {
    let res = app.path().resource_dir().ok()?.join("extension");
    if res.exists() {
        return Some(res);
    }
    // Development checkout.
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extension/build");
    dev.exists().then(|| dev.canonicalize().unwrap_or(dev))
}

/// The folder a user picks in the browser's "Load unpacked" dialog (`.../extension/chromium`,
/// or the Firefox build), as a plain path that can be pasted into a file dialog.
pub fn extension_folder(app: &AppHandle, firefox: bool) -> Option<PathBuf> {
    let sub = if firefox { "firefox" } else { "chromium" };
    let dir = extension_dir(app)?.join(sub);
    let dir = match extension_copy_root() {
        Some(root) => {
            let copy = root.join(sub);
            match sync_dir(&dir, &copy) {
                Ok(()) => copy,
                Err(e) => {
                    tracing::warn!("could not copy the extension to {}: {e}", copy.display());
                    // An older copy still works, and the next start brings it up to date.
                    if copy.join(MANIFEST).exists() {
                        copy
                    } else {
                        dir
                    }
                }
            }
        }
        None => dir,
    };
    Some(file_dialog_path(dir))
}

fn file_dialog_path(path: PathBuf) -> PathBuf {
    // Strip the Windows verbatim prefix from drive and UNC paths before showing or copying them.
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return path;
    };
    match (prefix.kind(), path.to_str()) {
        (Prefix::VerbatimDisk(_), Some(text)) => PathBuf::from(&text[4..]),
        (Prefix::VerbatimUNC(_, _), Some(text)) => PathBuf::from(format!(r"\\{}", &text[8..])),
        _ => path,
    }
}

/// Where the copy is kept that the browser loads the extension from. A browser remembers an unpacked
/// extension only by its folder and drops it when the folder is gone, so it can't stay in the app's
/// own folder: uninstalling before an update, changing between the installers or unzipping a new
/// portable version removes or moves that one. The app refreshes the copy after an update.
/// `None` for a Microsoft Store install, whose data folder other programs can't see.
fn extension_copy_root() -> Option<PathBuf> {
    (!crate::packaged::is_packaged()).then(prism_core::paths::extension_dir)
}

/// Refresh the extension copies that exist (see `extension_copy_root`) on every start, so an
/// update brings the new extension along (the browser loads it on its next start).
pub fn refresh_extension_copies(app: &AppHandle) {
    let Some(root) = extension_copy_root() else {
        return;
    };
    for firefox in [false, true] {
        let sub = if firefox { "firefox" } else { "chromium" };
        if root.join(sub).exists() {
            let _ = extension_folder(app, firefox);
        }
    }
}

/// Starts (or focuses) the browser with a new window. Browsers refuse to open their internal
/// pages (`chrome://extensions`) from the command line, so the UI copies that address for the
/// user to paste.
pub fn open_browser(browser: &str) -> Result<(), String> {
    launch(browser, None).map_err(|e| format!("Could not start the browser: {e}"))
}

/// Prism's add-on in Firefox Add-ons (Firefox, Zen, Waterfox).
pub const FIREFOX_ADDON_URL: &str =
    "https://addons.mozilla.org/firefox/addon/prism-download-manager/";

/// Opens the add-on's store page in `browser` (Firefox, Zen or Waterfox).
pub fn open_extension_store(browser: &str) -> Result<(), String> {
    launch(browser, Some(FIREFOX_ADDON_URL))
        .map_err(|e| format!("Could not start the browser: {e}"))
}

#[cfg(windows)]
fn launch(browser: &str, url: Option<&str>) -> std::io::Result<()> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    // Browsers register their executable under "App Paths" (what the Run dialog uses).
    let app_path = |exe: &str| {
        let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
        [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
            .into_iter()
            .find_map(|root| {
                let v: String = RegKey::predef(root)
                    .open_subkey(&key)
                    .ok()?
                    .get_value("")
                    .ok()?;
                let p = PathBuf::from(v.trim_matches('"'));
                p.exists().then_some(p)
            })
    };
    let under = |var: &str, rel: &str| {
        std::env::var_os(var)
            .map(|d| PathBuf::from(d).join(rel))
            .filter(|p| p.exists())
    };
    let path = match browser {
        // Helium registers no App Paths (its chrome.exe would clash with Chrome's): it installs
        // to imput\Helium\Application (imputnet/helium-windows installer/helium.nsi).
        "helium" => under("LOCALAPPDATA", r"imput\Helium\Application\chrome.exe")
            .or_else(|| under("ProgramFiles", r"imput\Helium\Application\chrome.exe")),
        "zen" => app_path("zen.exe").or_else(|| under("ProgramFiles", r"Zen Browser\zen.exe")),
        "edge" => app_path("msedge.exe"),
        "brave" => app_path("brave.exe"),
        "vivaldi" => app_path("vivaldi.exe"),
        "opera" => app_path("opera.exe"),
        "firefox" => app_path("firefox.exe"),
        "waterfox" => {
            app_path("waterfox.exe").or_else(|| under("ProgramFiles", r"Waterfox\waterfox.exe"))
        }
        _ => app_path("chrome.exe"),
    }
    .ok_or_else(|| std::io::Error::other(format!("{browser} is not installed")))?;
    std::process::Command::new(path)
        .args(url)
        .spawn()
        .map(|_| ())
}

#[cfg(target_os = "macos")]
fn launch(browser: &str, url: Option<&str>) -> std::io::Result<()> {
    let apps: &[&str] = match browser {
        "edge" => &["Microsoft Edge"],
        "brave" => &["Brave Browser"],
        "vivaldi" => &["Vivaldi"],
        "opera" => &["Opera"],
        "chromium" => &["Chromium"],
        "helium" => &["Helium"],
        "firefox" => &["Firefox"],
        "waterfox" => &["Waterfox"],
        // Zen.app (older releases: "Zen Browser.app").
        "zen" => &["Zen", "Zen Browser"],
        _ => &["Google Chrome"],
    };
    for &app in apps {
        let status = std::process::Command::new("open")
            .args(["-a", app])
            .args(url)
            .status()?;
        if status.success() {
            return Ok(());
        }
    }
    Err(std::io::Error::other(format!("{browser} not found")))
}

/// Mirrors `src` into `dst` when the extension build differs (new app version). Works file by file:
/// the folder never goes missing, which would make a browser starting right then drop the extension.
/// The manifest is written last, so an interrupted update is repeated at the next start.
fn sync_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    // The start-up refresh and the setup screen may sync at the same time.
    static SYNC: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = SYNC.lock().unwrap_or_else(|e| e.into_inner());
    let stamp = |d: &Path| [MANIFEST, "background.js"].map(|f| std::fs::read(d.join(f)).ok());
    let current = stamp(src);
    if current[0].is_some() && current == stamp(dst) {
        return Ok(());
    }
    copy_dir(src, dst, Some(MANIFEST))?;
    std::fs::copy(src.join(MANIFEST), dst.join(MANIFEST))?;
    remove_dropped(src, dst)
}

/// Removes what is in `dst` but no longer in `src`.
fn remove_dropped(src: &Path, dst: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dst)? {
        let entry = entry?;
        let (from, path) = (src.join(entry.file_name()), entry.path());
        let is_dir = entry.file_type()?.is_dir();
        if !from.exists() {
            if is_dir {
                std::fs::remove_dir_all(&path)?;
            } else {
                std::fs::remove_file(&path)?;
            }
        } else if is_dir {
            remove_dropped(&from, &path)?;
        }
    }
    Ok(())
}

/// Copies the files of `src` over those in `dst`, all but `skip` at the top level.
fn copy_dir(src: &Path, dst: &Path, skip: Option<&str>) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        if skip.is_some_and(|name| entry.file_name() == name) {
            continue;
        }
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &to, None)?;
        } else {
            std::fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::sync_dir;
    use std::fs;
    use std::path::Path;

    #[cfg(windows)]
    #[test]
    fn browser_file_dialog_uses_standard_windows_paths() {
        use super::file_dialog_path;
        use std::path::PathBuf;

        for (input, expected) in [
            (
                r"\\?\C:\Prism 日本語\extension\chromium",
                r"C:\Prism 日本語\extension\chromium",
            ),
            (
                r"\\?\UNC\server\share\Prism\extension\firefox",
                r"\\server\share\Prism\extension\firefox",
            ),
            (
                r"C:\Prism\extension\chromium",
                r"C:\Prism\extension\chromium",
            ),
            (r"\\?\Volume{1234}\Prism", r"\\?\Volume{1234}\Prism"),
        ] {
            assert_eq!(
                file_dialog_path(PathBuf::from(input)),
                PathBuf::from(expected)
            );
        }
    }

    fn write_build(dir: &Path, version: &str, icon: &str) {
        fs::create_dir_all(dir.join("icons")).unwrap();
        fs::write(
            dir.join("manifest.json"),
            format!(r#"{{"version":"{version}"}}"#),
        )
        .unwrap();
        fs::write(dir.join("background.js"), format!("// {version}")).unwrap();
        fs::write(dir.join("icons").join(icon), "png").unwrap();
    }

    fn version(dir: &Path) -> String {
        fs::read_to_string(dir.join("manifest.json")).unwrap()
    }

    /// The copy the browser loads the extension from stays put across runs and follows updates.
    #[test]
    fn extension_copy_stays_and_follows_updates() {
        let tmp = tempfile::tempdir().unwrap();
        let build = |id: &str| tmp.path().join(format!("app_{id}/extension/chromium"));
        let copy = tmp.path().join("data/extension/chromium");

        write_build(&build("aaaaaa"), "1.0.4", "old.png");
        sync_dir(&build("aaaaaa"), &copy).unwrap();
        fs::remove_dir_all(tmp.path().join("app_aaaaaa")).unwrap();
        assert_eq!(version(&copy), r#"{"version":"1.0.4"}"#);
        assert!(copy.join("background.js").exists() && copy.join("icons/old.png").exists());

        // Next run of the same version: the copy is left as it is.
        write_build(&build("bbbbbb"), "1.0.4", "old.png");
        fs::write(copy.join("untouched"), "").unwrap();
        sync_dir(&build("bbbbbb"), &copy).unwrap();
        assert!(copy.join("untouched").exists());

        // Updated app: the copy becomes the new build, without the files it dropped.
        write_build(&build("cccccc"), "1.0.5", "new.png");
        sync_dir(&build("cccccc"), &copy).unwrap();
        assert_eq!(version(&copy), r#"{"version":"1.0.5"}"#);
        assert!(copy.join("icons/new.png").exists());
        assert!(!copy.join("icons/old.png").exists() && !copy.join("untouched").exists());

        // An update that was cut short (the manifest is still the old one) is finished next time.
        write_build(&build("dddddd"), "1.0.6", "new.png");
        fs::write(copy.join("background.js"), "// 1.0.6").unwrap();
        sync_dir(&build("dddddd"), &copy).unwrap();
        assert_eq!(version(&copy), r#"{"version":"1.0.6"}"#);
    }
}

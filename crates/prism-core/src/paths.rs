//! Well-known locations of Prism's per-user data.
//!
//! The layout must stay in sync with `prism-native-host`, which reads `ipc.json`
//! from the same directory to find the running app.

use std::path::PathBuf;

/// Environment variable that overrides the data directory (tests, portable mode).
pub const DATA_DIR_ENV: &str = "PRISM_DATA_DIR";

/// Per-user application data directory.
///
/// * Windows: `%APPDATA%\Prism`
/// * macOS:   `~/Library/Application Support/Prism`
///
/// A `portable.txt` file next to the executable switches to `<exe dir>/data`.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(DATA_DIR_ENV) {
        return PathBuf::from(dir);
    }
    if let Some(portable) = portable_dir() {
        return portable;
    }
    profile_dir()
}

/// Where the browser extension is kept for browsers to load. In the user's profile for the portable
/// copy too: its own folder is replaced or moved with a new version, and browsers drop an extension
/// whose folder is gone.
pub fn extension_dir() -> PathBuf {
    let base = match std::env::var_os(DATA_DIR_ENV) {
        Some(dir) => PathBuf::from(dir),
        None => profile_dir(),
    };
    base.join("extension")
}

fn profile_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Prism")
}

fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    dir.join("portable.txt").exists().then(|| dir.join("data"))
}

pub fn database_path() -> PathBuf {
    data_dir().join("prism.db")
}

pub fn ipc_file() -> PathBuf {
    data_dir().join("ipc.json")
}

pub fn logs_dir() -> PathBuf {
    data_dir().join("logs")
}

/// Directory for managed tools (yt-dlp, ffmpeg).
pub fn tools_dir() -> PathBuf {
    data_dir().join("tools")
}

/// Default folder for finished downloads (`~/Downloads/Prism` style is avoided:
/// IDM users expect category sub-folders directly under Downloads).
pub fn default_download_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Takes over what the web view and the window positions stored under the app's previous ID
/// (`old`): Tauri keeps them in folders named after the ID. Must run before the first window.
/// A folder that already exists under the new ID stays as it is.
pub fn adopt_app_dirs(old: &str, new: &str) {
    let bases = [
        dirs::config_dir(),
        dirs::data_dir(),
        dirs::data_local_dir(),
        dirs::cache_dir(),
    ];
    for base in bases.into_iter().flatten() {
        if let Err(e) = adopt_dir(&base, old, new) {
            tracing::warn!("could not take over {}: {e}", base.join(old).display());
        }
    }
}

/// Renames `base/old` to `base/new`, unless there is nothing to rename or `new` exists.
fn adopt_dir(base: &std::path::Path, old: &str, new: &str) -> std::io::Result<()> {
    let (old, new) = (base.join(old), base.join(new));
    if !old.is_dir() || new.exists() {
        return Ok(());
    }
    std::fs::rename(old, new)
}

pub fn ensure_dirs() -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir())?;
    std::fs::create_dir_all(logs_dir())?;
    std::fs::create_dir_all(tools_dir())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_of_the_previous_app_id_are_taken_over_once() {
        let base = tempfile::tempdir().unwrap();
        let (old, new) = (base.path().join("old.id"), base.path().join("new.id"));
        // Nothing there yet.
        adopt_dir(base.path(), "old.id", "new.id").unwrap();
        assert!(!new.exists());

        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("state.json"), "first").unwrap();
        adopt_dir(base.path(), "old.id", "new.id").unwrap();
        assert!(!old.exists());
        assert_eq!(std::fs::read(new.join("state.json")).unwrap(), b"first");

        // Another app's folder under the old ID later doesn't replace ours.
        std::fs::create_dir(&old).unwrap();
        adopt_dir(base.path(), "old.id", "new.id").unwrap();
        assert!(old.exists());
        assert_eq!(std::fs::read(new.join("state.json")).unwrap(), b"first");
    }
}

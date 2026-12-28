//! Taskbar, title bar and tray icons in the accent colour, changed while the app runs. The
//! program's own icon (shortcuts, installer, pinned to the taskbar) is part of the file and stays.

use prism_core::accent::{self, Rgb};
use prism_core::settings::Appearance;
use std::sync::Mutex;
use tauri::AppHandle;
use tauri::image::Image;

/// The accent's colour in the logo now; `None` while the icons keep their own colours.
static BASE: Mutex<Option<Rgb>> = Mutex::new(None);

fn base() -> Option<Rgb> {
    *BASE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes the accent from the settings; whether it changed the icons' colour.
fn take(a: &Appearance) -> bool {
    let new = accent::logo_base(a);
    let mut base = BASE.lock().unwrap_or_else(|e| e.into_inner());
    std::mem::replace(&mut *base, new) != new
}

/// At startup, before the tray icon and with the main window already there.
pub fn start(app: &AppHandle, a: &Appearance) {
    if take(a) {
        #[cfg(windows)]
        window::apply_all(app);
        #[cfg(not(windows))]
        let _ = app;
    }
}

/// After a settings change.
pub fn sync(app: &AppHandle, a: &Appearance) {
    if take(a) {
        #[cfg(windows)]
        window::apply_all(app);
        crate::tray::redraw(app);
    }
}

/// A new window: the icon it opens with is the program's.
pub fn new_window(window: &tauri::WebviewWindow) {
    #[cfg(windows)]
    if base().is_some() {
        window::apply(window);
    }
    #[cfg(not(windows))]
    let _ = window;
}

fn recoloured(png: &[u8], shades: [Rgb; 3]) -> Option<Image<'static>> {
    let picture = Image::from_bytes(png).ok()?;
    let (width, height) = (picture.width(), picture.height());
    let rgba = accent::recolour(picture.rgba(), width as usize, shades);
    Some(Image::new_owned(rgba, width / 2, height))
}

/// The tray icon in the accent, or `None` to use the usual one. macOS tints its icon itself.
pub fn tray_icon(active: bool, light_taskbar: bool) -> Option<Image<'static>> {
    if cfg!(target_os = "macos") {
        return None;
    }
    // "light" glyphs are for dark taskbars.
    let png: &[u8] = match (active, light_taskbar) {
        (false, false) => include_bytes!("../icons/accent/tray-idle-light.png"),
        (true, false) => include_bytes!("../icons/accent/tray-downloading-light.png"),
        (false, true) => include_bytes!("../icons/accent/tray-idle-dark.png"),
        (true, true) => include_bytes!("../icons/accent/tray-downloading-dark.png"),
    };
    recoloured(png, accent::tray_shades(base()?, light_taskbar))
}

#[cfg(windows)]
mod window {
    use super::{Rgb, accent, base, recoloured};
    use std::sync::Mutex;
    use tauri::{AppHandle, Manager, WebviewWindow};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIcon, DestroyIcon, HICON, ICON_BIG, ICON_SMALL, SM_CXICON, SM_CXSMICON, SendMessageW,
        WM_SETICON,
    };

    /// From assets/brand/_build, by size.
    const SIZES: [(i32, &[u8]); 7] = [
        (16, include_bytes!("../icons/accent/app-16.png")),
        (20, include_bytes!("../icons/accent/app-20.png")),
        (24, include_bytes!("../icons/accent/app-24.png")),
        (32, include_bytes!("../icons/accent/app-32.png")),
        (40, include_bytes!("../icons/accent/app-40.png")),
        (48, include_bytes!("../icons/accent/app-48.png")),
        (64, include_bytes!("../icons/accent/app-64.png")),
    ];
    /// The logo's own colours, to go back to the default accent.
    const OWN: [Rgb; 3] = [[0xff, 0x6f, 0x7f], [0x6f, 0x5c, 0xff], [0x17, 0xc3, 0xb2]];

    /// The icons every window shares: title bar and taskbar.
    struct Pair {
        base: Option<Rgb>,
        small: isize,
        big: isize,
    }
    static ICONS: Mutex<Option<Pair>> = Mutex::new(None);

    fn icon(size: i32, shades: [Rgb; 3]) -> Option<HICON> {
        let (_, png) = SIZES.iter().find(|(s, _)| *s >= size).unwrap_or(&SIZES[6]);
        let image = recoloured(png, shades)?;
        let (width, height) = (image.width() as i32, image.height() as i32);
        let mut bgra = image.rgba().to_vec();
        for p in bgra.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        // Unused with an alpha channel, but asked for: one bit a pixel, rows of whole words.
        let mask = vec![0u8; (width as usize).div_ceil(16) * 2 * height as usize];
        // SAFETY: both buffers hold the size given, and Windows copies them.
        let icon = unsafe {
            CreateIcon(
                std::ptr::null_mut(),
                width,
                height,
                1,
                32,
                mask.as_ptr(),
                bgra.as_ptr(),
            )
        };
        (!icon.is_null()).then_some(icon)
    }

    fn create() -> Option<Pair> {
        let base = base();
        let shades = base.map_or(OWN, accent::icon_shades);
        // SAFETY: plain queries.
        let (small, big) = unsafe {
            let dpi = GetDpiForSystem();
            (
                GetSystemMetricsForDpi(SM_CXSMICON, dpi),
                GetSystemMetricsForDpi(SM_CXICON, dpi),
            )
        };
        Some(Pair {
            base,
            small: icon(small, shades)? as isize,
            big: icon(big, shades)? as isize,
        })
    }

    fn set(window: &WebviewWindow, icons: &Pair) {
        let Ok(hwnd) = window.hwnd() else { return };
        // SAFETY: a window of this program; the icons live until every window has newer ones.
        unsafe {
            SendMessageW(hwnd.0 as _, WM_SETICON, ICON_SMALL as usize, icons.small);
            SendMessageW(hwnd.0 as _, WM_SETICON, ICON_BIG as usize, icons.big);
        }
    }

    /// On the main thread, where the windows live: nothing waits for it while it holds the lock.
    fn on_main(app: &AppHandle, run: impl FnOnce(&AppHandle) + Send + 'static) {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || run(&handle));
    }

    pub fn apply_all(app: &AppHandle) {
        on_main(app, |app| {
            let mut icons = ICONS.lock().unwrap_or_else(|e| e.into_inner());
            let Some(new) = create() else {
                tracing::warn!("could not make the window icons in the accent colour");
                return;
            };
            for window in app.webview_windows().values() {
                set(window, &new);
            }
            if let Some(old) = icons.replace(new) {
                // SAFETY: made by `icon`; no window uses them now.
                unsafe {
                    DestroyIcon(old.small as HICON);
                    DestroyIcon(old.big as HICON);
                }
            }
        });
    }

    pub fn apply(window: &WebviewWindow) {
        let window = window.clone();
        let app = window.app_handle().clone();
        on_main(&app, move |app| {
            let icons = ICONS.lock().unwrap_or_else(|e| e.into_inner());
            match icons.as_ref() {
                Some(pair) if pair.base == base() => set(&window, pair),
                _ => {
                    drop(icons);
                    apply_all(app);
                }
            }
        });
    }
}

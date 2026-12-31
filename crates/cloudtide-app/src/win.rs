//! Small things only Windows knows.
use crate::{R, err};
use std::path::PathBuf;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SPI_GETWORKAREA, SystemParametersInfoW};
use windows::core::w;

/// Signalled by a second copy; both copies open the same one.
fn show_event() -> windows::core::Result<HANDLE> {
    unsafe { CreateEventW(None, false, false, w!("app.cloudtide.desktop-show")) }
}

/// False when CloudTide runs already; that copy then opens its window.
pub fn first_copy() -> bool {
    // The name 0.1 used too, so an old and a new copy never sync side by side.
    let mutex = unsafe { CreateMutexW(None, true, w!("app.cloudtide.desktop-sim")) };
    // The handle stays open on purpose: it is the lock.
    if mutex.is_err() || unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
        return true;
    }
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if let Ok(e) = show_event() {
            let _ = SetEvent(e);
        }
    }
    false
}

pub fn on_second_start(show: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let Ok(e) = show_event() else { return };
        while unsafe { WaitForSingleObject(e, INFINITE) }.0 == 0 {
            show();
        }
    });
}

/// The main screen without the taskbar, in physical pixels: x, y, width, height.
pub fn work_area() -> Option<[f32; 4]> {
    let mut r = RECT::default();
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut r).cast()), Default::default()) }.ok()?;
    Some([r.left, r.top, r.right - r.left, r.bottom - r.top].map(|v| v as f32))
}

/// Windows 11 rounds the window like its own panels; Windows 10 has no such setting.
pub fn round_corners(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) else { return };
    let round = DWMWCP_ROUND;
    unsafe {
        let hwnd = windows::Win32::Foundation::HWND(h.hwnd.get() as _);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), size_of_val(&round) as u32);
    }
}

/// The entry in the user's Run key; the uninstaller removes it by this name.
pub fn autolaunch() -> R<auto_launch::AutoLaunch> {
    let exe = std::env::current_exe().map_err(err)?.display().to_string();
    auto_launch::AutoLaunchBuilder::new().set_app_name("CloudTide").set_app_path(&exe).set_args(&["--minimized"]).build().map_err(err)
}

/// shortcut: 0.1 drew its window with WebView2, which left its cache here; drop once nobody updates from 0.1.
pub fn remove_webview_cache() {
    if let Ok(d) = std::env::var("LOCALAPPDATA") {
        let _ = std::fs::remove_dir_all(PathBuf::from(d).join("app.cloudtide.desktop").join("EBWebView"));
    }
}

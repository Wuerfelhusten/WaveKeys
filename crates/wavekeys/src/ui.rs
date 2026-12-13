// Copyright (c) Modding Forge

//! The Slint windows (`ui/app.slint`) and what they share: accent color,
//! Mica and placement.

/// Code generated from `ui/app.slint`.
#[allow(
    unused_qualifications,
    clippy::all,
    clippy::pedantic,
    clippy::undocumented_unsafe_blocks
)]
mod generated {
    slint::include_modules!();
}

pub use generated::{NoteLine, SettingsWindow, Theme, UpdateDialog, WhatsNewDialog};

use crate::{
    overlay::Monitor,
    platform::{backdrop, theme},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, RECT},
    UI::WindowsAndMessaging::{
        GetWindowRect, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos,
    },
};

/// The WinUI accent color (`AccentFillColorDefault`) for the current theme.
pub fn accent() -> slint::Color {
    let theme::Rgb(r, g, b) = theme::accent();
    slint::Color::from_rgb_u8(r, g, b)
}

/// The native handle of a shown window.
pub fn hwnd(window: &slint::Window) -> Option<HWND> {
    let handle = window.window_handle();
    match handle.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// Finishes showing `window`: Mica in the app theme, centered on the monitor
/// under the cursor when `center` is set, and in front of other windows.
pub fn present(window: &slint::Window, center: bool) {
    let Some(handle) = hwnd(window) else { return };
    backdrop::apply_mica(handle, theme::apps_use_dark_mode());
    if center {
        center_on_cursor_monitor(handle);
    }
    // SAFETY: `handle` is one of our live windows.
    let _ = unsafe { SetForegroundWindow(handle) };
}

/// Moves `window` to the middle of the work area of the monitor under the cursor.
fn center_on_cursor_monitor(window: HWND) {
    let Some(monitor) = Monitor::at_cursor() else {
        return;
    };
    let mut frame = RECT::default();
    // SAFETY: `window` is our live window; `frame` is a valid out parameter.
    if unsafe { GetWindowRect(window, &raw mut frame) }.is_err() {
        return;
    }
    let area = monitor.work_area;
    let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
    let x = area.left + (area.right - area.left - width) / 2;
    let y = area.top + ((area.bottom - area.top - height) / 2).max(0);
    // SAFETY: moves our own window without resizing or reordering it.
    let _ = unsafe {
        SetWindowPos(
            window,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
}

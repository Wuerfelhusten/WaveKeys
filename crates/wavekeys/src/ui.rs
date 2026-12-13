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
use slint::ComponentHandle;
use std::sync::OnceLock;
use tracing::info;
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1},
    UI::WindowsAndMessaging::{
        GetWindowRect, GetWindowTextW, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
        SetForegroundWindow, SetWindowPos,
    },
};

/// How long [`present`] waits for the native window: 50 x 10 ms.
const WINDOW_WAIT_ATTEMPTS: u32 = 50;
const WINDOW_WAIT_STEP: std::time::Duration = std::time::Duration::from_millis(10);

/// Whether the windows can show Mica, which Windows draws behind their
/// transparent pixels (see [`theme::mica_available`]). The windows are
/// presented through DirectComposition, so this works on every graphics card.
pub fn mica() -> bool {
    log_graphics_adapter();
    theme::mica_available()
}

/// Logs the graphics adapter once, to help with display problems.
fn log_graphics_adapter() {
    static LOGGED: OnceLock<()> = OnceLock::new();
    LOGGED.get_or_init(|| {
        if let Some((name, vendor)) = primary_adapter() {
            info!(gpu = %name, vendor = format!("{vendor:#06x}"), "graphics adapter");
        }
    });
}

/// Name and vendor ID of the first graphics adapter, which draws the desktop.
fn primary_adapter() -> Option<(String, u32)> {
    // SAFETY: plain DXGI calls; the description is a fixed-size array.
    let description = unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        factory.EnumAdapters1(0).ok()?.GetDesc1().ok()?
    };
    let name = &description.Description;
    let length = name
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(name.len());
    Some((
        String::from_utf16_lossy(&name[..length]),
        description.VendorId,
    ))
}

/// Applies the Windows look to a window's `Theme`: the WinUI accent color
/// (`AccentFillColorDefault`) and whether Mica shows behind it.
pub fn style(theme: &Theme<'_>) {
    let theme::Rgb(r, g, b) = theme::accent();
    theme.set_accent(slint::Color::from_rgb_u8(r, g, b));
    theme.set_mica(mica());
}

/// The native handle of a shown window.
pub fn hwnd(window: &slint::Window) -> Option<HWND> {
    let handle = window.window_handle();
    match handle.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// Finishes showing a window: Mica (or its opaque fallback) in the app theme,
/// centered on the monitor under the cursor when `center` is set, and in
/// front of other windows.
pub fn present<C>(component: &C, center: bool)
where
    C: ComponentHandle + 'static,
    for<'a> Theme<'a>: slint::Global<'a, C>,
{
    present_when_created(component.as_weak(), center, 0);
}

/// Slint creates the native window asynchronously when it is shown from a
/// running event loop; wait for it before applying Mica and placing it.
fn present_when_created<C>(component: slint::Weak<C>, center: bool, attempt: u32)
where
    C: ComponentHandle + 'static,
    for<'a> Theme<'a>: slint::Global<'a, C>,
{
    let Some(strong) = component.upgrade() else {
        return;
    };
    let Some(handle) = hwnd(strong.window()) else {
        if attempt < WINDOW_WAIT_ATTEMPTS {
            slint::Timer::single_shot(WINDOW_WAIT_STEP, move || {
                present_when_created(component, center, attempt + 1);
            });
        } else {
            tracing::warn!("the window was not created in time; it keeps the default look");
        }
        return;
    };
    let component = strong;
    let (dark, mica) = (theme::apps_use_dark_mode(), mica());
    info!(
        title = %title(handle),
        mica,
        dark,
        waited_ms = attempt * WINDOW_WAIT_STEP.as_millis() as u32,
        "window shown"
    );
    style(&component.global::<Theme<'_>>());
    backdrop::apply(handle, dark, mica);
    if center {
        center_on_cursor_monitor(handle);
    }
    // SAFETY: `handle` is one of our live windows.
    let _ = unsafe { SetForegroundWindow(handle) };
}

/// The title of `window`, to tell windows apart in the log.
fn title(window: HWND) -> String {
    let mut text = [0_u16; 128];
    // SAFETY: `window` is our live window; `text` is a valid buffer.
    let length = unsafe { GetWindowTextW(window, &mut text) };
    String::from_utf16_lossy(&text[..usize::try_from(length).unwrap_or(0)])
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

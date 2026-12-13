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
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};
use tracing::info;
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{
        Dxgi::{CreateDXGIFactory1, IDXGIFactory1},
        Gdi::{GetDC, ReleaseDC},
        OpenGL::{DescribePixelFormat, GetPixelFormat, PIXELFORMATDESCRIPTOR},
    },
    UI::WindowsAndMessaging::{
        GetWindowRect, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos,
    },
};

/// PCI vendor ID of AMD graphics.
const AMD: u32 = 0x1002;

/// Set once a window turned out to have no alpha channel.
static OPAQUE_SURFACE: AtomicBool = AtomicBool::new(false);

/// Whether the windows can show Mica: Windows draws it (see
/// [`theme::mica_available`]) and the graphics driver lets transparent
/// pixels of our OpenGL windows through. AMD drivers draw them black.
pub fn mica() -> bool {
    theme::mica_available() && !OPAQUE_SURFACE.load(Ordering::Relaxed) && !amd_graphics()
}

fn amd_graphics() -> bool {
    static IS_AMD: OnceLock<bool> = OnceLock::new();
    *IS_AMD.get_or_init(|| {
        let Some((name, vendor)) = primary_adapter() else {
            return false;
        };
        info!(gpu = %name, vendor = format!("{vendor:#06x}"), "graphics adapter");
        vendor == AMD
    })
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

/// Whether the OpenGL pixel format of `window` has an alpha channel, which
/// transparent pixels need; `None` before the renderer set one.
fn has_alpha(window: HWND) -> Option<bool> {
    // SAFETY: the device context of our own window is released below; the
    // descriptor is a valid out parameter of the size passed.
    unsafe {
        let dc = GetDC(Some(window));
        let format = GetPixelFormat(dc);
        let mut descriptor = PIXELFORMATDESCRIPTOR::default();
        let described = format != 0
            && DescribePixelFormat(
                dc,
                format,
                size_of::<PIXELFORMATDESCRIPTOR>() as u32,
                Some(&raw mut descriptor),
            ) != 0;
        ReleaseDC(Some(window), dc);
        described.then_some(descriptor.cAlphaBits > 0)
    }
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
    C: ComponentHandle,
    for<'a> Theme<'a>: slint::Global<'a, C>,
{
    let Some(handle) = hwnd(component.window()) else {
        return;
    };
    if has_alpha(handle) == Some(false) && !OPAQUE_SURFACE.swap(true, Ordering::Relaxed) {
        info!("the graphics driver offers no transparent windows; using opaque backgrounds");
    }
    style(&component.global::<Theme<'_>>());
    backdrop::apply(handle, theme::apps_use_dark_mode(), mica());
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

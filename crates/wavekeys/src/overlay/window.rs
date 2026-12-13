// Copyright (c) Modding Forge

//! Click-through, non-activating top-most popup window with a DWM backdrop.

use anyhow::{Context as _, bail};
use std::ffi::c_void;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{
                DWM_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
                DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
                DWMWINDOWATTRIBUTE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
            },
            Gdi::{
                GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::MARGINS,
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, HTTRANSPARENT,
                HWND_TOPMOST, MA_NOACTIVATE, RegisterClassW, SW_HIDE, SWP_NOACTIVATE,
                SWP_SHOWWINDOW, SetWindowPos, ShowWindow, WM_MOUSEACTIVATE, WM_NCHITTEST,
                WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::w,
};

/// A monitor's work area (excluding the taskbar) and its DPI.
#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    /// Work area in physical pixels.
    pub work_area: RECT,
    /// Effective DPI; 96 is 100 %.
    pub dpi: u32,
}

impl Monitor {
    /// The monitor under the mouse cursor.
    pub fn at_cursor() -> Option<Self> {
        let mut cursor = POINT::default();
        // SAFETY: `cursor` is a valid out parameter.
        unsafe { GetCursorPos(&raw mut cursor) }.ok()?;
        // SAFETY: no preconditions.
        Self::of(unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST) })
    }

    /// Work area and DPI of `monitor`.
    pub fn of(monitor: HMONITOR) -> Option<Self> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info.cbSize` is set as required.
        if !unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool() {
            return None;
        }
        let (mut dpi, mut dpi_y) = (96, 96);
        // SAFETY: valid out parameters; on failure 96 DPI is kept.
        let _ =
            unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut dpi_y) };
        Some(Self {
            work_area: info.rcWork,
            dpi,
        })
    }
}

/// The overlay's native window.
#[derive(Debug)]
pub struct OverlayWindow {
    handle: HWND,
}

impl OverlayWindow {
    /// Creates the hidden window.
    pub fn create() -> anyhow::Result<Self> {
        // SAFETY: handle of this executable.
        let instance = unsafe { GetModuleHandleW(None) }.context("get module handle")?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: w!("WaveKeys.Overlay"),
            ..Default::default()
        };
        // SAFETY: `class` is fully initialized with static strings.
        if unsafe { RegisterClassW(&raw const class) } == 0 {
            bail!("register the overlay window class");
        }
        // SAFETY: creates a popup of the class registered above.
        let handle = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT,
                class.lpszClassName,
                w!("WaveKeys volume"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )
        }
        .context("create the overlay window")?;
        apply_backdrop(handle);
        Ok(Self { handle })
    }

    /// Native handle.
    pub fn handle(&self) -> HWND {
        self.handle
    }

    /// Moves, resizes and shows the window without activating it.
    pub fn show_at(&self, x: i32, y: i32, width: i32, height: i32) {
        // SAFETY: `handle` is our live window.
        let result = unsafe {
            SetWindowPos(
                self.handle,
                Some(HWND_TOPMOST),
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
        if let Err(error) = result {
            tracing::warn!(%error, "could not place the overlay");
        }
    }

    /// Hides the window.
    pub fn hide(&self) {
        hide(self.handle);
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        // SAFETY: the window is ours and destroyed once.
        let _ = unsafe { DestroyWindow(self.handle) };
    }
}

/// Hides `window`; usable from timer callbacks that only hold the handle.
pub fn hide(window: HWND) {
    // SAFETY: hiding a window has no preconditions beyond a valid handle.
    let _ = unsafe { ShowWindow(window, SW_HIDE) };
}

/// Dark acrylic backdrop with rounded corners, like the Windows flyouts.
fn apply_backdrop(window: HWND) {
    fn set<T>(window: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) {
        // SAFETY: `value` points to a `T` of the size passed.
        let result = unsafe {
            DwmSetWindowAttribute(
                window,
                attribute,
                std::ptr::from_ref(value).cast::<c_void>(),
                size_of::<T>() as u32,
            )
        };
        if let Err(error) = result {
            tracing::debug!(%error, ?attribute, "DWM attribute not supported");
        }
    }
    set(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &1u32);
    set(window, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND);
    set::<DWM_SYSTEMBACKDROP_TYPE>(window, DWMWA_SYSTEMBACKDROP_TYPE, &DWMSBT_TRANSIENTWINDOW);
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: extends the backdrop behind the whole client area.
    let _ = unsafe { DwmExtendFrameIntoClientArea(window, &raw const margins) };
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // SAFETY: default handling of all other messages.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

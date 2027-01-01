// Copyright (c) Modding Forge

//! Single instance: a second start asks the running instance to open its
//! settings and exits.

use super::wide;
use anyhow::{Context as _, bail};
use std::{
    cell::RefCell,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT,
            WAIT_OBJECT_0, WPARAM,
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateMutexW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW,
            GetWindowThreadProcessId, HWND_MESSAGE, PostMessageW, RegisterClassW, WINDOW_EX_STYLE,
            WINDOW_STYLE, WM_APP, WM_CLOSE, WNDCLASSW,
        },
    },
    core::{PCWSTR, w},
};

const CLASS: PCWSTR = w!("WaveKeys.Instance");
const WM_ACTIVATE_INSTANCE: u32 = WM_APP + 1;

thread_local! {
    static ON_ACTIVATE: RefCell<Option<Box<dyn Fn()>>> = RefCell::new(None);
}

/// Outcome of [`acquire`].
pub enum Startup {
    /// This is the only instance; keep the guard alive while running.
    First(InstanceGuard),
    /// Another instance runs and was asked to open its settings.
    AlreadyRunning,
}

/// Holds the instance mutex and the message window.
#[derive(Debug)]
pub struct InstanceGuard {
    mutex: HANDLE,
    window: HWND,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // SAFETY: both handles were created by `acquire` and are released once.
        unsafe {
            let _ = DestroyWindow(self.window);
            let _ = CloseHandle(self.mutex);
        }
    }
}

/// Claims the single instance. `on_activate` runs on this thread when a later
/// start asks for the settings. With a `wait`, a running instance gets that
/// long to exit first (after an update). Must be called on the UI thread.
pub fn acquire(on_activate: impl Fn() + 'static, wait: Duration) -> anyhow::Result<Startup> {
    let deadline = Instant::now() + wait;
    let mutex = loop {
        // SAFETY: plain named-mutex creation; `GetLastError` is read right after.
        let mutex = unsafe { CreateMutexW(None, false, w!("Local\\WaveKeys")) }
            .context("create the instance mutex")?;
        // SAFETY: no preconditions.
        if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
            if !wait.is_zero() {
                tracing::info!(
                    waited_ms = (Instant::now() + wait - deadline).as_millis(),
                    "the previous instance has exited"
                );
            }
            break mutex;
        }
        // SAFETY: `mutex` is a valid handle we no longer need.
        let _ = unsafe { CloseHandle(mutex) };
        if Instant::now() >= deadline {
            activate_running();
            return Ok(Startup::AlreadyRunning);
        }
        thread::sleep(Duration::from_millis(100));
    };
    ON_ACTIVATE.with(|slot| *slot.borrow_mut() = Some(Box::new(on_activate)));
    let window = create_message_window().inspect_err(|_| {
        // SAFETY: `mutex` is valid and not stored anywhere else.
        let _ = unsafe { CloseHandle(mutex) };
    })?;
    Ok(Startup::First(InstanceGuard { mutex, window }))
}

/// Ends the running instance, if any, and waits until its process has exited,
/// so that its files can be deleted.
pub fn quit_running(wait: Duration) -> anyhow::Result<()> {
    let Some(window) = running_window() else {
        return Ok(());
    };
    let mut id = 0;
    // SAFETY: `id` outlives the call; a stale window only leaves it at 0.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut id)) };
    // SAFETY: opens the process only for waiting.
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, id) }
        .context("open the running WaveKeys")?;
    // SAFETY: `process` is valid until it is closed below.
    let result = unsafe {
        PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0))
            .map(|()| WaitForSingleObject(process, wait.as_millis() as u32))
    };
    // SAFETY: `process` was opened above and is closed once.
    let _ = unsafe { CloseHandle(process) };
    if result.context("ask WaveKeys to exit")? != WAIT_OBJECT_0 {
        bail!("WaveKeys did not exit in time");
    }
    Ok(())
}

/// The message window of the running instance.
fn running_window() -> Option<HWND> {
    // SAFETY: searching message-only windows by class name.
    unsafe { FindWindowExW(Some(HWND_MESSAGE), None, CLASS, PCWSTR::null()) }.ok()
}

fn activate_running() {
    if let Some(window) = running_window() {
        // SAFETY: posting a private message to the other instance's window.
        let _ = unsafe { PostMessageW(Some(window), WM_ACTIVATE_INSTANCE, WPARAM(0), LPARAM(0)) };
    }
}

fn create_message_window() -> anyhow::Result<HWND> {
    // SAFETY: handle of this executable.
    let instance = unsafe { GetModuleHandleW(None) }.context("get module handle")?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance.into(),
        lpszClassName: CLASS,
        ..Default::default()
    };
    // SAFETY: `class` is fully initialized and its strings are static.
    if unsafe { RegisterClassW(&raw const class) } == 0 {
        bail!("register the instance window class");
    }
    let title = wide("WaveKeys");
    // SAFETY: creates a message-only window of the class registered above.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS,
            PCWSTR(title.as_ptr()),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance.into()),
            None,
        )
    }
    .context("create the instance window")
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_ACTIVATE_INSTANCE {
        ON_ACTIVATE.with(|slot| {
            if let Some(callback) = slot.borrow().as_ref() {
                callback();
            }
        });
        return LRESULT(0);
    }
    if message == WM_CLOSE {
        let _ = slint::quit_event_loop();
        return LRESULT(0);
    }
    // SAFETY: default handling of all other messages.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

// Copyright (c) Modding Forge

//! Settings window. Every change is applied immediately and saved shortly after.

/// Code generated from `ui/settings.slint`.
#[allow(
    unused_qualifications,
    clippy::all,
    clippy::pedantic,
    clippy::undocumented_unsafe_blocks
)]
mod ui {
    slint::include_modules!();
}

use self::ui::{SettingsWindow, Theme};
use crate::{
    backend::Connection,
    overlay::{Monitor, Overlay},
    platform::{autostart, backdrop, fonts, shell, theme},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::{
    CloseRequestResponse, ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel,
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};
use tokio::sync::watch;
use tracing::warn;
use wavekeys_core::{
    ChannelLevel, Config, ControlScope, OutputTarget, OverlayConfig, config::SYSTEM_FONT,
};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
    UI::WindowsAndMessaging::{
        GetWindowRect, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos,
    },
};

const SAVE_DELAY: Duration = Duration::from_millis(500);
const SYSTEM_FONT_LABEL: &str = "Windows default";
const ACTIVE_OUTPUT_LABEL: &str = "Active output in Wave Link";
const CHANNEL_VOLUME_LABEL: &str = "Channel volume (all mixes)";
const NOTHING_LABEL: &str = "Not available";

/// The settings window and the configuration it edits.
pub struct Settings {
    this: Weak<Settings>,
    /// Exists only while the window is open: an idle tray app keeps no
    /// window or graphics driver loaded.
    window: RefCell<Option<SettingsWindow>>,
    overlay: Rc<RefCell<Overlay>>,
    config_tx: watch::Sender<Config>,
    save_timer: Timer,
    visible: Cell<bool>,
    state: RefCell<State>,
}

/// Values behind the rows of the drop-down lists.
#[derive(Default)]
struct State {
    connection: Connection,
    /// Installed fonts, listed when the window opens for the first time.
    fonts: Option<Vec<String>>,
    mixes: Vec<Option<String>>,
    channels: Vec<Option<String>>,
    /// Mix of each "In <mix>" row of the channel level list (row 0 is overall).
    channel_level_mixes: Vec<String>,
    /// Output of each device row after "Active output".
    outputs: Vec<OutputTarget>,
}

impl Settings {
    /// Creates the settings controller; the window itself is created when it
    /// opens. `config_tx` holds the current settings and receives every change.
    pub fn new(config_tx: watch::Sender<Config>, overlay: Rc<RefCell<Overlay>>) -> Rc<Self> {
        Rc::new_cyclic(|this| Self {
            this: this.clone(),
            window: RefCell::new(None),
            overlay,
            config_tx,
            save_timer: Timer::default(),
            visible: Cell::new(false),
            state: RefCell::default(),
        })
    }

    fn window(&self) -> Option<SettingsWindow> {
        self.window
            .borrow()
            .as_ref()
            .map(ComponentHandle::clone_strong)
    }

    fn create_window(&self) -> anyhow::Result<SettingsWindow> {
        if let Some(window) = self.window() {
            return Ok(window);
        }
        let window = SettingsWindow::new()?;
        window.set_version(env!("CARGO_PKG_VERSION").into());
        apply_accent(&window);
        self.connect_callbacks(&window);
        *self.window.borrow_mut() = Some(window.clone_strong());
        Ok(window)
    }

    /// Current overlay settings.
    pub fn overlay_config(&self) -> OverlayConfig {
        self.config_tx.borrow().overlay.clone()
    }

    /// Shows the window in front of other windows.
    pub fn show(&self) {
        let window = match self.create_window() {
            Ok(window) => window,
            Err(error) => {
                warn!(%error, "could not create the settings window");
                return;
            }
        };
        self.load();
        if let Err(error) = window.show() {
            warn!(%error, "could not show the settings window");
            return;
        }
        let opened = !self.visible.replace(true);
        if let Some(window) = self.hwnd() {
            backdrop::apply_mica(window, theme::apps_use_dark_mode());
            if opened {
                center_on_cursor_monitor(window);
            }
            // SAFETY: `window` is our live settings window.
            let _ = unsafe { SetForegroundWindow(window) };
        }
        self.update_preview();
    }

    /// Applies a changed accent color or app theme to the open window.
    pub fn refresh_colors(&self) {
        let Some(window) = self.window() else { return };
        apply_accent(&window);
        if let Some(handle) = self.hwnd() {
            backdrop::apply_mica(handle, theme::apps_use_dark_mode());
        }
    }

    /// Updates the selectable mixes, channels and outputs.
    pub fn set_connection(&self, connection: Connection) {
        self.state.borrow_mut().connection = connection;
        if self.window.borrow().is_some() {
            self.load_lists();
        }
    }

    fn connect_callbacks(&self, window: &SettingsWindow) {
        let this = self.this.clone();
        window.on_changed(move || upgrade(&this, Self::read));
        let this = self.this.clone();
        window.on_autostart_toggled(move |enabled| {
            upgrade(&this, |settings| settings.set_autostart(enabled));
        });
        window.on_open_url(|url| shell::open(&url));
        let this = self.this.clone();
        window.window().on_close_requested(move || {
            upgrade(&this, Self::closed);
            CloseRequestResponse::HideWindow
        });
    }

    /// Copies the settings into the window.
    fn load(&self) {
        let config = self.config_tx.borrow().clone();
        let Some(window) = self.window() else { return };
        let window = &window;
        window.set_mode(index_of(&ControlScope::ALL, &config.control_scope));
        window.set_step(config.step_percent);
        let overlay = &config.overlay;
        window.set_overlay_enabled(overlay.enabled);
        window.set_show_name(overlay.show_name);
        window.set_overlay_scale(overlay.scale);
        window.set_icon_scale(overlay.icon_scale);
        window.set_text_scale(overlay.text_scale);
        window.set_hide_after(overlay.hide_after_seconds);
        window.set_autostart(autostart::is_enabled());

        let mut state = self.state.borrow_mut();
        let fonts = state.fonts.get_or_insert_with(fonts::families);
        let labels = std::iter::once(SYSTEM_FONT_LABEL).chain(fonts.iter().map(String::as_str));
        window.set_fonts(model(labels));
        let font = fonts
            .iter()
            .position(|family| *family == overlay.font)
            .map_or(0, |index| index + 1);
        window.set_font(font as i32);
        drop(state);
        self.load_lists();
    }

    /// Fills the mix, channel and device lists and selects the configured entries.
    fn load_lists(&self) {
        let config = self.config_tx.borrow().clone();
        let mut state = self.state.borrow_mut();
        let connection = &state.connection;
        let Some(window) = self.window() else { return };
        let window = &window;
        window.set_connected(connection.connected);

        // Without a stored mix, preselect the one the fallback kind resolves to.
        let fallback_mix = config.mix_id.clone().or_else(|| {
            connection
                .mixes
                .iter()
                .find(|(_, name)| config.target_mix.matches(name))
                .map(|(id, _)| id.clone())
        });
        let (labels, mixes, selected) = rows(&connection.mixes, fallback_mix.as_ref(), "mix");
        window.set_mixes(model(labels.iter().map(String::as_str)));
        window.set_mix(selected);

        let (labels, channels, selected) =
            rows(&connection.channels, config.channel_id.as_ref(), "channel");
        window.set_channels(model(labels.iter().map(String::as_str)));
        window.set_channel(selected);

        let level_labels = std::iter::once(CHANNEL_VOLUME_LABEL.to_owned())
            .chain(
                connection
                    .mixes
                    .iter()
                    .map(|(_, name)| format!("In {name}")),
            )
            .collect::<Vec<_>>();
        let channel_level_mixes: Vec<String> =
            connection.mixes.iter().map(|(id, _)| id.clone()).collect();
        let level = match config.channel_level {
            ChannelLevel::Overall => 0,
            ChannelLevel::Mix => fallback_mix
                .as_ref()
                .and_then(|id| channel_level_mixes.iter().position(|mix| mix == id))
                .map_or(0, |index| index + 1),
        };
        window.set_channel_levels(model(level_labels.iter().map(String::as_str)));
        window.set_channel_level(level as i32);

        let mut outputs: Vec<OutputTarget> = connection
            .outputs
            .iter()
            .map(|(output, _)| output.clone())
            .collect();
        let mut device_labels: Vec<String> = std::iter::once(ACTIVE_OUTPUT_LABEL.to_owned())
            .chain(connection.outputs.iter().map(|(_, name)| name.clone()))
            .collect();
        if let Some(saved) = &config.output
            && !outputs.contains(saved)
        {
            outputs.push(saved.clone());
            device_labels.push("Saved device (unavailable)".to_owned());
        }
        let device = config
            .output
            .as_ref()
            .and_then(|saved| outputs.iter().position(|output| output == saved))
            .map_or(0, |index| index + 1);
        window.set_devices(model(device_labels.iter().map(String::as_str)));
        window.set_device(device as i32);

        state.mixes = mixes;
        state.channels = channels;
        state.channel_level_mixes = channel_level_mixes;
        state.outputs = outputs;
    }

    /// Reads the window into the settings.
    fn read(&self) {
        let Some(window) = self.window() else { return };
        let window = &window;
        let state = self.state.borrow();
        let mut config = self.config_tx.borrow().clone();
        config.control_scope = usize::try_from(window.get_mode())
            .ok()
            .and_then(|index| ControlScope::ALL.get(index).copied())
            .unwrap_or_default();
        if config.control_scope == ControlScope::Channel {
            match usize::try_from(window.get_channel_level() - 1) {
                Ok(index) => {
                    config.channel_level = ChannelLevel::Mix;
                    if let Some(mix) = state.channel_level_mixes.get(index) {
                        config.mix_id = Some(mix.clone());
                    }
                }
                Err(_) => config.channel_level = ChannelLevel::Overall,
            }
        } else if let Some(Some(mix)) = row(&state.mixes, window.get_mix()) {
            config.mix_id = Some(mix.clone());
        }
        if let Some(Some(channel)) = row(&state.channels, window.get_channel()) {
            config.channel_id = Some(channel.clone());
        }
        config.output = usize::try_from(window.get_device() - 1)
            .ok()
            .and_then(|index| state.outputs.get(index).cloned());
        config.step_percent = round_to(window.get_step(), 0.5);
        let overlay = &mut config.overlay;
        overlay.enabled = window.get_overlay_enabled();
        overlay.show_name = window.get_show_name();
        overlay.scale = round_to(window.get_overlay_scale(), 0.01);
        overlay.icon_scale = round_to(window.get_icon_scale(), 0.01);
        overlay.text_scale = round_to(window.get_text_scale(), 0.01);
        overlay.hide_after_seconds = round_to(window.get_hide_after(), 0.1);
        overlay.font = usize::try_from(window.get_font() - 1)
            .ok()
            .and_then(|index| state.fonts.as_ref()?.get(index).cloned())
            .unwrap_or_else(|| SYSTEM_FONT.to_owned());
        drop(state);
        self.commit(config);
    }

    /// Applies `config` and schedules saving it.
    fn commit(&self, config: Config) {
        let config = config.sanitized();
        let changed = self.config_tx.send_if_modified(|current| {
            let changed = *current != config;
            *current = config;
            changed
        });
        if !changed {
            return;
        }
        let config_tx = self.config_tx.clone();
        self.save_timer
            .start(TimerMode::SingleShot, SAVE_DELAY, move || {
                save(&config_tx.borrow());
            });
        self.update_preview();
    }

    fn set_autostart(&self, enabled: bool) {
        if let Err(error) = autostart::set(enabled) {
            warn!(%error, "could not change autostart");
            if let Some(window) = self.window() {
                window.set_autostart(autostart::is_enabled());
            }
        }
    }

    fn closed(&self) {
        self.visible.set(false);
        self.overlay.borrow_mut().hide();
        if self.save_timer.running() {
            self.save_timer.stop();
            save(&self.config_tx.borrow());
        }
        // Release the window and its graphics resources once this close event
        // is handled; it is created again on the next open.
        let this = self.this.clone();
        Timer::single_shot(Duration::ZERO, move || {
            upgrade(&this, |settings| {
                if !settings.visible.get() {
                    settings.window.borrow_mut().take();
                }
            });
        });
    }

    fn update_preview(&self) {
        if !self.visible.get() {
            return;
        }
        let config = self.overlay_config();
        let mut overlay = self.overlay.borrow_mut();
        if !config.enabled {
            overlay.hide();
            return;
        }
        let monitor = self
            .hwnd()
            .and_then(|window| {
                // SAFETY: `window` is our live settings window.
                Monitor::of(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) })
            })
            .or_else(Monitor::at_cursor);
        if let Some(monitor) = monitor {
            overlay.preview(&config, monitor);
        }
    }

    fn hwnd(&self) -> Option<HWND> {
        let window = self.window()?;
        let handle = window.window().window_handle();
        match handle.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
            _ => None,
        }
    }
}

/// Sets the WinUI accent color (`AccentFillColorDefault`) for the window.
fn apply_accent(window: &SettingsWindow) {
    let theme::Rgb(r, g, b) = theme::accent();
    window
        .global::<Theme<'_>>()
        .set_accent(slint::Color::from_rgb_u8(r, g, b));
}

/// Moves `window` to the middle of the work area of the monitor under the cursor.
fn center_on_cursor_monitor(window: HWND) {
    let Some(monitor) = Monitor::at_cursor() else {
        return;
    };
    let mut frame = RECT::default();
    // SAFETY: `window` is our live settings window; `frame` is a valid out parameter.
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

/// Runs `action` if the settings still exist; callbacks only hold weak references.
fn upgrade(settings: &Weak<Settings>, action: impl FnOnce(&Settings)) {
    if let Some(settings) = settings.upgrade() {
        action(&settings);
    }
}

/// Drop-down rows for `available` items: labels, the ID behind each row and
/// the row of `selected`. A selected ID Wave Link does not report gets an
/// extra row; an empty list gets a placeholder row without ID.
fn rows(
    available: &[(String, String)],
    selected: Option<&String>,
    kind: &str,
) -> (Vec<String>, Vec<Option<String>>, i32) {
    let mut labels: Vec<String> = available.iter().map(|(_, name)| name.clone()).collect();
    let mut ids: Vec<Option<String>> = available.iter().map(|(id, _)| Some(id.clone())).collect();
    if let Some(selected) = selected
        && !available.iter().any(|(id, _)| id == selected)
    {
        labels.push(format!("Saved {kind} (unavailable)"));
        ids.push(Some(selected.clone()));
    }
    if labels.is_empty() {
        labels.push(NOTHING_LABEL.to_owned());
        ids.push(None);
    }
    let index = selected
        .and_then(|selected| ids.iter().position(|id| id.as_ref() == Some(selected)))
        .unwrap_or_default();
    (labels, ids, index as i32)
}

fn row<T>(items: &[T], index: i32) -> Option<&T> {
    items.get(usize::try_from(index).ok()?)
}

fn index_of<T: PartialEq>(items: &[T], item: &T) -> i32 {
    items
        .iter()
        .position(|candidate| candidate == item)
        .unwrap_or_default() as i32
}

fn model<'a>(labels: impl Iterator<Item = &'a str>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        labels.map(SharedString::from).collect::<Vec<_>>(),
    ))
}

fn round_to(value: f32, step: f32) -> f32 {
    (value / step).round() * step
}

fn save(config: &Config) {
    if let Err(error) = config.save() {
        warn!(%error, "could not save the settings");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn available() -> Vec<(String, String)> {
        vec![
            ("p".to_owned(), "Personal Mix".to_owned()),
            ("s".to_owned(), "Stream Mix".to_owned()),
        ]
    }

    #[test]
    fn rows_select_the_saved_entry() {
        let (labels, ids, index) = rows(&available(), Some(&"s".to_owned()), "mix");
        assert_eq!(labels, ["Personal Mix", "Stream Mix"]);
        assert_eq!(ids[1].as_deref(), Some("s"));
        assert_eq!(index, 1);
    }

    #[test]
    fn missing_saved_entry_gets_its_own_row() {
        let (labels, ids, index) = rows(&available(), Some(&"gone".to_owned()), "mix");
        assert_eq!(labels[2], "Saved mix (unavailable)");
        assert_eq!(ids[2].as_deref(), Some("gone"));
        assert_eq!(index, 2);
    }

    #[test]
    fn empty_list_gets_a_placeholder_without_id() {
        let (labels, ids, index) = rows(&[], None, "channel");
        assert_eq!(labels, [NOTHING_LABEL]);
        assert_eq!(ids, [None]);
        assert_eq!(index, 0);
    }

    #[test]
    fn values_are_rounded_to_the_slider_step() {
        assert_eq!(round_to(2.74, 0.5), 2.5);
        assert!((round_to(1.234, 0.1) - 1.2).abs() < 1e-6);
    }
}

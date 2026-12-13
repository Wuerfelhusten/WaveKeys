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

use self::ui::{SettingsWindow, TargetItem};
use crate::{
    backend::Connection,
    overlay::{Monitor, Overlay},
    platform::{autostart, fonts, shell},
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
    Config, ControlScope, MixKind, OutputTarget, OverlayConfig, config::SYSTEM_FONT,
};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
    UI::WindowsAndMessaging::SetForegroundWindow,
};

const SAVE_DELAY: Duration = Duration::from_millis(500);
const SYSTEM_FONT_LABEL: &str = "Windows default";
const MIXES: i32 = 0;
const OUTPUTS: i32 = 1;

/// The settings window and the configuration it edits.
pub struct Settings {
    window: SettingsWindow,
    overlay: Rc<RefCell<Overlay>>,
    config_tx: watch::Sender<Config>,
    save_timer: Timer,
    visible: Cell<bool>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    connection: Connection,
    /// Installed fonts, listed when the window opens for the first time.
    fonts: Option<Vec<String>>,
    /// Targets behind the rows of the two lists, in display order.
    mix_rows: Vec<String>,
    output_rows: Vec<OutputTarget>,
}

impl Settings {
    /// Creates the (hidden) window. `config_tx` holds the current settings and
    /// receives every change.
    pub fn new(
        config_tx: watch::Sender<Config>,
        overlay: Rc<RefCell<Overlay>>,
    ) -> anyhow::Result<Rc<Self>> {
        let window = SettingsWindow::new()?;
        window.set_version(env!("CARGO_PKG_VERSION").into());
        let settings = Rc::new(Self {
            window,
            overlay,
            config_tx,
            save_timer: Timer::default(),
            visible: Cell::new(false),
            state: RefCell::default(),
        });
        settings.connect_callbacks();
        Ok(settings)
    }

    /// Current overlay settings.
    pub fn overlay_config(&self) -> OverlayConfig {
        self.config_tx.borrow().overlay.clone()
    }

    /// Shows the window in front of other windows.
    pub fn show(&self) {
        self.load();
        if let Err(error) = self.window.show() {
            warn!(%error, "could not show the settings window");
            return;
        }
        self.visible.set(true);
        if let Some(window) = self.hwnd() {
            // SAFETY: `window` is our live settings window.
            let _ = unsafe { SetForegroundWindow(window) };
        }
        self.update_preview();
    }

    /// Updates the lists of selectable mixes and outputs.
    pub fn set_connection(&self, connection: Connection) {
        self.state.borrow_mut().connection = connection;
        self.refresh_targets();
    }

    fn connect_callbacks(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        self.window.on_changed(move || upgrade(&this, Self::read));
        let this = Rc::downgrade(self);
        self.window.on_autostart_toggled(move |enabled| {
            upgrade(&this, |settings| settings.set_autostart(enabled));
        });
        let this = Rc::downgrade(self);
        self.window.on_target_toggled(move |list, row, selected| {
            upgrade(&this, |settings| {
                settings.toggle_target(list, row, selected);
            });
        });
        let this = Rc::downgrade(self);
        self.window.on_target_removed(move |list, row| {
            upgrade(&this, |settings| settings.toggle_target(list, row, false));
        });
        self.window.on_open_url(|url| shell::open(&url));
        let this = Rc::downgrade(self);
        self.window.window().on_close_requested(move || {
            upgrade(&this, Self::closed);
            CloseRequestResponse::HideWindow
        });
    }

    /// Copies the settings into the window.
    fn load(&self) {
        let config = self.config_tx.borrow().clone();
        let window = &self.window;
        window.set_scope(i32::from(config.control_scope == ControlScope::Global));
        window.set_mix(
            MixKind::ALL
                .iter()
                .position(|kind| *kind == config.target_mix)
                .unwrap_or_default() as i32,
        );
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
        let labels = std::iter::once(SYSTEM_FONT_LABEL)
            .chain(fonts.iter().map(String::as_str))
            .map(SharedString::from)
            .collect::<Vec<_>>();
        window.set_fonts(ModelRc::new(VecModel::from(labels)));
        let font = fonts
            .iter()
            .position(|family| *family == overlay.font)
            .map_or(0, |index| index + 1);
        window.set_font(font as i32);
        drop(state);
        self.refresh_targets();
    }

    /// Reads the window into the settings.
    fn read(&self) {
        let window = &self.window;
        let mut config = self.config_tx.borrow().clone();
        config.control_scope = if window.get_scope() == 1 {
            ControlScope::Global
        } else {
            ControlScope::Focus
        };
        config.target_mix = usize::try_from(window.get_mix())
            .ok()
            .and_then(|index| MixKind::ALL.get(index).copied())
            .unwrap_or_default();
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
            .and_then(|index| self.state.borrow().fonts.as_ref()?.get(index).cloned())
            .unwrap_or_else(|| SYSTEM_FONT.to_owned());
        self.commit(config);
    }

    fn toggle_target(&self, list: i32, row: i32, selected: bool) {
        let Ok(row) = usize::try_from(row) else {
            return;
        };
        let mut config = self.config_tx.borrow().clone();
        let state = self.state.borrow();
        match list {
            MIXES => {
                if let Some(id) = state.mix_rows.get(row) {
                    set_member(&mut config.target_mix_ids, id, selected);
                }
            }
            OUTPUTS => {
                if let Some(output) = state.output_rows.get(row) {
                    set_member(&mut config.target_outputs, output, selected);
                }
            }
            _ => {}
        }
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
        self.refresh_targets();
        self.update_preview();
    }

    fn set_autostart(&self, enabled: bool) {
        if let Err(error) = autostart::set(enabled) {
            warn!(%error, "could not change autostart");
            self.window.set_autostart(autostart::is_enabled());
        }
    }

    fn closed(&self) {
        self.visible.set(false);
        self.overlay.borrow().hide();
        if self.save_timer.running() {
            self.save_timer.stop();
            save(&self.config_tx.borrow());
        }
    }

    /// Rebuilds both target lists from what Wave Link offers and what is selected.
    fn refresh_targets(&self) {
        let config = self.config_tx.borrow().clone();
        let mut state = self.state.borrow_mut();
        let (mixes, mix_rows) = rows(
            &state.connection.mixes,
            &config.target_mix_ids,
            "Unavailable mix",
        );
        let (outputs, output_rows) = rows(
            &state.connection.outputs,
            &config.target_outputs,
            "Unavailable device",
        );
        state.mix_rows = mix_rows;
        state.output_rows = output_rows;
        self.window.set_connected(state.connection.connected);
        self.window
            .set_explicit_targets(config.has_explicit_targets());
        self.window.set_mixes(ModelRc::new(VecModel::from(mixes)));
        self.window
            .set_outputs(ModelRc::new(VecModel::from(outputs)));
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
        let handle = self.window.window().window_handle();
        match handle.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
            _ => None,
        }
    }
}

/// Runs `action` if the settings still exist; callbacks only hold weak references.
fn upgrade(settings: &Weak<Settings>, action: impl FnOnce(&Settings)) {
    if let Some(settings) = settings.upgrade() {
        action(&settings);
    }
}

/// List rows: everything Wave Link offers, then selected entries it does not
/// report (anymore), which can be removed.
fn rows<T: Clone + PartialEq>(
    available: &[(T, String)],
    selected: &[T],
    unavailable: &str,
) -> (Vec<TargetItem>, Vec<T>) {
    let offered = available.iter().map(|(target, name)| {
        let item = TargetItem {
            label: name.into(),
            selected: selected.contains(target),
            available: true,
        };
        (item, target.clone())
    });
    let missing = selected
        .iter()
        .filter(|target| !available.iter().any(|(known, _)| known == *target))
        .map(|target| {
            let item = TargetItem {
                label: unavailable.into(),
                selected: true,
                available: false,
            };
            (item, target.clone())
        });
    offered.chain(missing).unzip()
}

fn set_member<T: Clone + PartialEq>(list: &mut Vec<T>, item: &T, present: bool) {
    let index = list.iter().position(|existing| existing == item);
    match (present, index) {
        (true, None) => list.push(item.clone()),
        (false, Some(index)) => {
            list.remove(index);
        }
        _ => {}
    }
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

    #[test]
    fn rows_list_offered_targets_then_missing_selections() {
        let available = [("a".to_owned(), "Personal".to_owned())];
        let selected = ["gone".to_owned(), "a".to_owned()];
        let (items, ids) = rows(&available, &selected, "Unavailable mix");
        assert_eq!(ids, ["a", "gone"]);
        assert!(items[0].selected && items[0].available);
        assert_eq!(items[1].label, "Unavailable mix");
        assert!(!items[1].available);
    }

    #[test]
    fn membership_is_toggled_without_duplicates() {
        let mut list = vec![1, 2];
        set_member(&mut list, &2, true);
        set_member(&mut list, &3, true);
        set_member(&mut list, &1, false);
        assert_eq!(list, [2, 3]);
    }

    #[test]
    fn values_are_rounded_to_the_slider_step() {
        assert_eq!(round_to(2.74, 0.5), 2.5);
        assert!((round_to(1.234, 0.1) - 1.2).abs() < 1e-6);
    }
}

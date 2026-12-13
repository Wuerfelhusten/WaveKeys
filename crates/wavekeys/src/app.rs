// Copyright (c) Modding Forge

//! Tray app: wires the backend, keyboard hook, overlay, settings and tray
//! together and runs the UI event loop.

use crate::{
    backend::{self, Event},
    logging,
    overlay::Overlay,
    platform::{
        self, autostart, focus, hook,
        instance::{self, Startup},
        theme,
    },
    settings::Settings,
    tray::{self, Tray},
    update::Updater,
};
use anyhow::Context as _;
use std::{cell::RefCell, rc::Rc, time::Duration};
use tokio::sync::mpsc;
use tracing::{info, warn};
use wavekeys_core::Config;

/// Runs the tray app. `after_update` is set when the installer starts the new
/// version.
/// How long a start after an update waits for the old instance to exit.
const UPDATE_WAIT: Duration = Duration::from_secs(15);

pub fn run(after_update: bool) -> anyhow::Result<()> {
    // Log first, so that the single-instance check and the settings
    // migration are in the log too.
    let first_start = Config::path().is_ok_and(|path| !path.exists());
    logging::to_file(&configured_log_level());
    info!(
        version = env!("CARGO_PKG_VERSION"),
        after_update,
        executable = ?std::env::current_exe().ok(),
        "WaveKeys started"
    );
    platform::init_com();
    select_ui_backend()?;
    let (commands_tx, mut commands) = mpsc::unbounded_channel();
    let activate = commands_tx.clone();
    let _instance = match instance::acquire(
        move || {
            let _ = activate.send(tray::Command::OpenSettings);
        },
        if after_update {
            UPDATE_WAIT
        } else {
            Duration::ZERO
        },
    )? {
        Startup::First(guard) => guard,
        Startup::AlreadyRunning => {
            info!("WaveKeys already runs; asked it to open its settings");
            return Ok(());
        }
    };

    let config = Config::load();
    info!(
        windows_build = theme::windows_build(),
        transparency = theme::transparency_enabled(),
        dark = theme::apps_use_dark_mode(),
        "display"
    );
    let config = config.unwrap_or_else(|error| {
        warn!(%error, "using default settings");
        Config::default()
    });
    log_settings(&config, first_start);
    if let Err(error) = autostart::refresh() {
        warn!(%error, "could not update the autostart entry");
    }

    let (events_tx, mut events) = mpsc::unbounded_channel();
    let backend = backend::spawn(config, events_tx)?;
    hook::install(backend.keys.clone(), backend.key_gate.clone())?;
    let _foreground = focus::watch(backend.foreground)?;

    let overlay = Overlay::new(theme::accent_for_dark_mode(), backend.actions.clone())?;
    let settings = Settings::new(backend.config, Rc::clone(&overlay));
    let tray = Rc::new(Tray::create(commands_tx)?);
    let _updater = Updater::start(Rc::clone(&settings));

    let _color_watcher = follow_colors(Rc::clone(&overlay), Rc::clone(&settings))?;

    let (ui_settings, ui_tray) = (Rc::clone(&settings), Rc::clone(&tray));
    slint::spawn_local(async move {
        while let Some(event) = events.recv().await {
            match event {
                Event::Feedback(feedback) => overlay
                    .borrow_mut()
                    .show(&feedback, &ui_settings.overlay_config()),
                Event::Connection(connection) => {
                    ui_tray.set_connected(connection.connected);
                    ui_settings.set_connection(connection);
                }
            }
        }
    })
    .context("start the event handler")?;

    let paused = backend.paused;
    let ui_settings = Rc::clone(&settings);
    slint::spawn_local(async move {
        while let Some(command) = commands.recv().await {
            tracing::debug!(?command, "tray command");
            match command {
                tray::Command::OpenSettings => ui_settings.show(),
                tray::Command::TogglePause => {
                    paused.send_replace(tray.is_paused());
                }
                tray::Command::Quit => {
                    let _ = slint::quit_event_loop();
                }
            }
        }
    })
    .context("start the command handler")?;

    if first_start {
        settings.show();
    }
    slint::run_event_loop_until_quit().context("run the UI event loop")?;
    info!("WaveKeys stopped");
    Ok(())
}

/// Slint on winit, drawn with Direct3D 12 and presented through
/// DirectComposition like WinUI: DWM then puts Mica behind the transparent
/// pixels on every graphics card. (OpenGL windows turn black on AMD.) Mica is
/// requested when a window is created, so it is in place before the window
/// first appears. The graphics device is only created with the first window.
fn select_ui_backend() -> anyhow::Result<()> {
    use slint::{
        wgpu_30::{WGPUConfiguration, WGPUSettings, wgpu},
        winit_030::winit::platform::windows::{BackdropType, WindowAttributesExtWindows},
    };
    let mut wgpu_settings = WGPUSettings::default();
    wgpu_settings.backends = wgpu::Backends::DX12;
    wgpu_settings.backend_options.dx12.presentation_system =
        wgpu::Dx12SwapchainKind::DxgiFromVisual;
    slint::BackendSelector::new()
        .backend_name("winit".to_owned())
        .renderer_name("femtovg-wgpu".to_owned())
        .require_wgpu_30(WGPUConfiguration::Automatic(wgpu_settings))
        .with_winit_window_attributes_hook(|attributes| {
            if crate::ui::mica() {
                attributes.with_system_backdrop(BackdropType::MainWindow)
            } else {
                attributes
            }
        })
        .select()
        .context("initialize the UI backend")
}

/// Applies accent color, theme and transparency changes live while the
/// returned watcher lives.
fn follow_colors(
    overlay: Rc<RefCell<Overlay>>,
    settings: Rc<Settings>,
) -> anyhow::Result<Option<theme::ColorWatcher>> {
    let (colors_tx, mut colors) = mpsc::unbounded_channel();
    let watcher = theme::ColorWatcher::new(move || {
        let _ = colors_tx.send(());
    })
    .inspect_err(|error| warn!(%error, "accent color changes are not followed"))
    .ok();
    slint::spawn_local(async move {
        while colors.recv().await.is_some() {
            info!(
                accent = ?theme::accent(),
                dark = theme::apps_use_dark_mode(),
                transparency = theme::transparency_enabled(),
                "Windows colors changed"
            );
            overlay
                .borrow_mut()
                .set_accent(theme::accent_for_dark_mode());
            settings.refresh_colors();
        }
    })
    .context("start the color handler")?;
    Ok(watcher)
}

/// The settings and the autostart state, as a starting point for reports.
fn log_settings(config: &Config, first_start: bool) {
    info!(
        first_start,
        mode = ?config.control_scope,
        mix = ?config.mix_id,
        channel = ?config.channel_id,
        output = ?config.output,
        step = config.step_percent,
        overlay = config.overlay.enabled,
        endpoint = %config.endpoint,
        autostart = autostart::is_enabled(),
        "settings"
    );
}

/// The log level from the settings file, read before the settings themselves
/// so that loading them is logged.
fn configured_log_level() -> String {
    Config::path()
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|table| table.get("log_level")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| "info".to_owned())
}

// Copyright (c) Modding Forge

//! On-screen volume overlay, shown above the taskbar after a change.

mod layout;
mod renderer;
mod window;

use crate::platform::theme::Rgb;
use layout::Layout;
use renderer::{Renderer, Scene};
use std::time::Duration;
use wavekeys_core::{Feedback, Icon, OverlayConfig, config::SYSTEM_FONT};
pub use window::Monitor;
use window::OverlayWindow;

/// Gap between the overlay and the bottom of the work area, in logical pixels.
const TASKBAR_GAP: f32 = 20.0;

/// The overlay window and its renderer. Lives on the UI thread.
pub struct Overlay {
    window: OverlayWindow,
    /// Created on first use and recreated after a GPU device loss.
    renderer: Option<Renderer>,
    hide_timer: slint::Timer,
    accent: Rgb,
}

impl Overlay {
    pub fn new(accent: Rgb) -> anyhow::Result<Self> {
        Ok(Self {
            window: OverlayWindow::create()?,
            renderer: None,
            hide_timer: slint::Timer::default(),
            accent,
        })
    }

    /// Shows `feedback` on the monitor under the cursor and hides it after
    /// the configured time.
    pub fn show(&mut self, feedback: &Feedback, config: &OverlayConfig) {
        let Some(monitor) = Monitor::at_cursor() else {
            return;
        };
        self.present(feedback, config, monitor);
        let window = self.window.handle();
        self.hide_timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_secs_f32(config.hide_after_seconds),
            move || window::hide(window),
        );
    }

    /// Shows sample content on `monitor` until [`Overlay::hide`].
    pub fn preview(&mut self, config: &OverlayConfig, monitor: Monitor) {
        self.hide_timer.stop();
        let sample = Feedback {
            name: "Personal Mix".to_owned(),
            icon: Icon::Named("headphones".to_owned()),
            percent: 65.0,
            muted: false,
        };
        self.present(&sample, config, monitor);
    }

    pub fn hide(&self) {
        self.hide_timer.stop();
        self.window.hide();
    }

    fn present(&mut self, feedback: &Feedback, config: &OverlayConfig, monitor: Monitor) {
        let layout = Layout::new(config, monitor.dpi);
        let scene = Scene {
            feedback,
            layout: &layout,
            font: (config.font != SYSTEM_FONT).then_some(config.font.as_str()),
            accent: self.accent,
        };
        if let Err(error) = self.draw(&scene) {
            tracing::warn!(%error, "could not draw the overlay");
            return;
        }
        let area = monitor.work_area;
        let gap = (TASKBAR_GAP * monitor.dpi as f32 / 96.0).round() as i32;
        let (width, height) = (layout.width as i32, layout.height as i32);
        self.window.show_at(
            area.left + (area.right - area.left - width) / 2,
            area.bottom - height - gap,
            width,
            height,
        );
    }

    fn draw(&mut self, scene: &Scene<'_>) -> windows::core::Result<()> {
        if self.renderer.is_none() {
            self.renderer = Some(Renderer::new(self.window.handle())?);
        }
        let renderer = self.renderer.as_mut().expect("renderer was just created");
        let result = renderer.draw(scene);
        if result.is_err() {
            // Most failures are device losses; start over with a new device next time.
            self.renderer = None;
        }
        result
    }
}

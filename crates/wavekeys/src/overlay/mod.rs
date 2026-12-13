// Copyright (c) Modding Forge

//! On-screen volume overlay, shown above the taskbar after a change, like the
//! Windows 11 volume flyout: it flies in and out, stays while the mouse is on
//! it, the slider can be dragged and a click on the speaker toggles mute.

mod layout;
mod material;
mod renderer;
mod window;

use crate::platform::theme::Rgb;
use layout::{Layout, Point};
use renderer::{HIDE_DURATION, Renderer, Scene};
use std::{
    cell::{OnceCell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};
use tokio::sync::mpsc;
use wavekeys_core::{Action, Feedback, Icon, OverlayConfig, config::SYSTEM_FONT};
pub use window::Monitor;
use window::{OverlayWindow, Pointer};

/// Gap between the flyout and the taskbar, in logical pixels, as in Windows.
const TASKBAR_GAP: f32 = 14.0;

/// What is on screen.
struct Shown {
    feedback: Feedback,
    config: OverlayConfig,
    monitor: Monitor,
    layout: Layout,
    /// Real feedback reacts to the mouse; the settings preview does not.
    interactive: bool,
}

/// The overlay window and its renderer. Lives on the UI thread.
pub struct Overlay {
    this: Weak<RefCell<Overlay>>,
    window: OverlayWindow,
    /// Created on first use and recreated after a GPU device loss.
    renderer: Option<Renderer>,
    accent: Rgb,
    actions: mpsc::UnboundedSender<Action>,
    shown: Option<Shown>,
    /// Starts the fly-out after the display time.
    hide_timer: slint::Timer,
    /// Hides the window once the fly-out animation is over.
    finish_timer: slint::Timer,
    hovered: bool,
    dragging: bool,
}

impl Overlay {
    /// Creates the hidden overlay. Mouse actions on it go to `actions`.
    pub fn new(
        accent: Rgb,
        actions: mpsc::UnboundedSender<Action>,
    ) -> anyhow::Result<Rc<RefCell<Self>>> {
        // The window exists before the overlay; its mouse handler finds the
        // overlay through this cell once it is created.
        let target: Rc<OnceCell<Weak<RefCell<Self>>>> = Rc::default();
        let pointer_target = Rc::clone(&target);
        let window = OverlayWindow::create(move |pointer| {
            if let Some(overlay) = pointer_target.get().and_then(Weak::upgrade)
                && let Ok(mut overlay) = overlay.try_borrow_mut()
            {
                overlay.on_pointer(pointer);
            }
        })?;
        let overlay = Rc::new_cyclic(|this: &Weak<RefCell<Self>>| {
            RefCell::new(Self {
                this: this.clone(),
                window,
                renderer: None,
                accent,
                actions,
                shown: None,
                hide_timer: slint::Timer::default(),
                finish_timer: slint::Timer::default(),
                hovered: false,
                dragging: false,
            })
        });
        let _ = target.set(Rc::downgrade(&overlay));
        Ok(overlay)
    }

    /// Uses a new accent color, e.g. after the user changed it in Windows.
    pub fn set_accent(&mut self, accent: Rgb) {
        if self.accent != accent {
            self.accent = accent;
            self.redraw();
        }
    }

    /// Shows `feedback` and hides it after the configured time. Flies in on
    /// the monitor under the cursor, or updates in place if already visible.
    pub fn show(&mut self, feedback: &Feedback, config: &OverlayConfig) {
        let mut feedback = feedback.clone();
        let monitor = match &self.shown {
            Some(shown) if shown.interactive => {
                if self.dragging {
                    // The slider follows the mouse, not the confirmation.
                    feedback.percent = shown.feedback.percent;
                }
                Some(shown.monitor)
            }
            _ => Monitor::at_cursor(),
        };
        let Some(monitor) = monitor else { return };
        self.present(feedback, config, monitor, true);
        self.schedule_hide();
    }

    /// Shows sample content on `monitor` until [`Overlay::hide`].
    pub fn preview(&mut self, config: &OverlayConfig, monitor: Monitor) {
        let sample = Feedback {
            name: "Personal Mix".to_owned(),
            icon: Icon::Speaker,
            percent: 65.0,
            muted: false,
        };
        self.hide_timer.stop();
        self.present(sample, config, monitor, false);
    }

    /// Flies out and hides.
    pub fn hide(&mut self) {
        self.hide_timer.stop();
        if self.shown.is_none() {
            return;
        }
        if let Some(renderer) = &self.renderer
            && let Some(shown) = &self.shown
        {
            let _ = renderer.fly_out(shown.monitor.dpi as f32 / 96.0);
        }
        self.window.set_hit_area(None);
        self.shown = None;
        self.hovered = false;
        self.dragging = false;
        let this = self.this.clone();
        self.finish_timer
            .start(slint::TimerMode::SingleShot, HIDE_DURATION, move || {
                if let Some(overlay) = this.upgrade()
                    && let Ok(overlay) = overlay.try_borrow()
                    && overlay.shown.is_none()
                {
                    overlay.window.hide();
                }
            });
    }

    fn present(
        &mut self,
        feedback: Feedback,
        config: &OverlayConfig,
        monitor: Monitor,
        interactive: bool,
    ) {
        let layout = Layout::new(config, monitor.dpi);
        let font = (config.font != SYSTEM_FONT).then_some(config.font.as_str());
        let scene = Scene {
            feedback: &feedback,
            layout: &layout,
            font,
            accent: self.accent,
        };
        if let Err(error) = self.draw(&scene, monitor.dpi) {
            tracing::warn!(%error, "could not draw the overlay");
            return;
        }
        let scale = monitor.dpi as f32 / 96.0;
        // Hidden or flying out: fly in. Visible: just update.
        let appearing = self.shown.is_none();
        let previewing = !interactive;
        self.finish_timer.stop();
        let area = monitor.work_area;
        let gap = (TASKBAR_GAP * scale).round() as i32;
        let (width, height) = (layout.width as i32, layout.height as i32);
        let margin = layout.margin as i32;
        let card_width = layout.card.width() as i32;
        let card_height = layout.card.height() as i32;
        tracing::debug!(
            preview = previewing,
            appearing,
            dpi = monitor.dpi,
            work_area = ?(area.left, area.top, area.right, area.bottom),
            name = %feedback.name,
            percent = feedback.percent,
            muted = feedback.muted,
            "showing the overlay"
        );
        self.window.show_at(
            area.left + (area.right - area.left - card_width) / 2 - margin,
            area.bottom - gap - card_height - margin - test_offset(),
            width,
            height,
        );
        if let Some(renderer) = &self.renderer {
            let animated = if previewing {
                renderer.settle()
            } else if appearing {
                renderer.fly_in(scale)
            } else {
                Ok(())
            };
            if let Err(error) = animated {
                tracing::debug!(%error, "overlay animation failed");
            }
        }
        self.window.set_hit_area(interactive.then_some(layout.card));
        self.shown = Some(Shown {
            feedback,
            config: config.clone(),
            monitor,
            layout,
            interactive,
        });
    }

    /// Redraws the current content, e.g. while dragging.
    fn redraw(&mut self) {
        let Some(shown) = self.shown.take() else {
            return;
        };
        let font = (shown.config.font != SYSTEM_FONT).then_some(shown.config.font.as_str());
        let scene = Scene {
            feedback: &shown.feedback,
            layout: &shown.layout,
            font,
            accent: self.accent,
        };
        if let Err(error) = self.draw(&scene, shown.monitor.dpi) {
            tracing::warn!(%error, "could not draw the overlay");
        }
        self.shown = Some(shown);
    }

    fn draw(&mut self, scene: &Scene<'_>, dpi: u32) -> windows::core::Result<()> {
        if self.renderer.is_none() {
            self.renderer = Some(Renderer::new(self.window.handle()).inspect_err(|error| {
                tracing::warn!(%error, "could not create the overlay renderer");
            })?);
            tracing::info!("overlay renderer created");
        }
        let renderer = self.renderer.as_mut().expect("renderer was just created");
        let result = renderer.draw(scene, dpi);
        if result.is_err() {
            // Most failures are device losses; start over with a new device next time.
            tracing::info!("dropping the overlay renderer after a drawing error");
            self.renderer = None;
        }
        result
    }

    /// Starts the display time unless the mouse holds the overlay open.
    fn schedule_hide(&mut self) {
        let Some(shown) = &self.shown else { return };
        if self.hovered || self.dragging {
            self.hide_timer.stop();
            return;
        }
        let this = self.this.clone();
        self.hide_timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_secs_f32(shown.config.hide_after_seconds),
            move || {
                if let Some(overlay) = this.upgrade()
                    && let Ok(mut overlay) = overlay.try_borrow_mut()
                {
                    overlay.hide();
                }
            },
        );
    }

    fn on_pointer(&mut self, pointer: Pointer) {
        let Some(shown) = &self.shown else { return };
        if !shown.interactive {
            return;
        }
        let layout = &shown.layout;
        match pointer {
            Pointer::Move(point) => {
                self.hovered = true;
                self.hide_timer.stop();
                if self.dragging {
                    self.drag_to(point);
                }
            }
            Pointer::Leave => {
                self.hovered = false;
                self.schedule_hide();
            }
            Pointer::Down(point) if layout.icon_hit.contains(point) => {
                self.toggle_mute();
            }
            Pointer::Down(point) if layout.rail_hit.contains(point) => {
                self.dragging = true;
                self.hide_timer.stop();
                self.drag_to(point);
            }
            Pointer::Down(_) => {}
            Pointer::Up => {
                if self.dragging {
                    self.dragging = false;
                    self.schedule_hide();
                }
            }
        }
    }

    /// Moves the slider under the mouse and sets the level.
    fn drag_to(&mut self, point: Point) {
        let Some(shown) = &mut self.shown else { return };
        let rail = shown.layout.rail;
        let fraction = ((point.x - rail.left) / rail.width()).clamp(0.0, 1.0);
        let percent = (fraction * 100.0).round();
        if (percent - shown.feedback.percent).abs() < 0.5 {
            return;
        }
        shown.feedback.percent = percent;
        let _ = self.actions.send(Action::Set(percent / 100.0));
        self.redraw();
    }

    fn toggle_mute(&mut self) {
        let Some(shown) = &mut self.shown else { return };
        // Show the new state right away; Wave Link's confirmation follows.
        shown.feedback.muted = !shown.feedback.muted;
        let _ = self.actions.send(Action::ToggleMute);
        self.redraw();
    }
}

/// Debug builds only: `WAVEKEYS_OVERLAY_OFFSET=<pixels>` moves the overlay up, so
/// it can be compared side by side with the Windows flyout.
fn test_offset() -> i32 {
    if !cfg!(debug_assertions) {
        return 0;
    }
    std::env::var("WAVEKEYS_OVERLAY_OFFSET")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

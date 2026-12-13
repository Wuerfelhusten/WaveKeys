// Copyright (c) Modding Forge

//! Windows theme and accent colors, as WinUI 3 uses them.

use anyhow::Context as _;
use windows::{
    Foundation::TypedEventHandler,
    UI::ViewManagement::{UIColorType, UISettings},
    core::IInspectable,
};

/// RGB color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// The light accent shade Windows uses for controls in dark mode
/// (`AccentFillColorDefault`), e.g. the filled part of sliders.
pub fn accent_for_dark_mode() -> Rgb {
    color(UIColorType::AccentLight2).unwrap_or(Rgb(153, 235, 255))
}

/// `AccentFillColorDefault` for the current app theme: a light accent shade
/// in dark mode, a dark one in light mode.
pub fn accent() -> Rgb {
    if apps_use_dark_mode() {
        accent_for_dark_mode()
    } else {
        color(UIColorType::AccentDark1).unwrap_or(Rgb(0, 95, 184))
    }
}

/// Whether apps use the dark theme (Settings > Personalization > Colors).
pub fn apps_use_dark_mode() -> bool {
    // The foreground color is white in dark mode.
    color(UIColorType::Foreground)
        .is_none_or(|Rgb(r, g, b)| u16::from(r) + u16::from(g) + u16::from(b) > 382)
}

fn color(kind: UIColorType) -> Option<Rgb> {
    UISettings::new()
        .and_then(|settings| settings.GetColorValue(kind))
        .map(|color| Rgb(color.R, color.G, color.B))
        .ok()
}

/// Reports changes of the accent color or the app theme while it lives.
pub struct ColorWatcher {
    settings: UISettings,
    token: i64,
}

impl ColorWatcher {
    /// Calls `on_change` (on a background thread) whenever Windows colors change.
    pub fn new(on_change: impl Fn() + Send + Sync + 'static) -> anyhow::Result<Self> {
        let settings = UISettings::new().context("create UISettings")?;
        let token = settings
            .ColorValuesChanged(&TypedEventHandler::<UISettings, IInspectable>::new(
                move |_, _| {
                    on_change();
                    Ok(())
                },
            ))
            .context("subscribe to color changes")?;
        Ok(Self { settings, token })
    }
}

impl Drop for ColorWatcher {
    fn drop(&mut self) {
        let _ = self.settings.RemoveColorValuesChanged(self.token);
    }
}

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

/// Whether Windows draws transparency effects (Settings > Personalization >
/// Colors; energy saver turns them off too). Without them, Mica and the
/// blurred wallpaper are not drawn.
pub fn transparency_enabled() -> bool {
    UISettings::new()
        .and_then(|settings| settings.AdvancedEffectsEnabled())
        .unwrap_or(true)
}

/// The Windows build number, e.g. 26100; 0 if unknown.
pub fn windows_build() -> u32 {
    windows_registry::LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|key| key.get_string("CurrentBuildNumber"))
        .ok()
        .and_then(|build| build.parse().ok())
        .unwrap_or(0)
}

/// First build with the Mica system backdrop (Windows 11 22H2).
const MICA_BUILD: u32 = 22621;

/// Whether windows can show Mica now. Otherwise they need an opaque
/// background, or their transparent parts turn black.
pub fn mica_available() -> bool {
    windows_build() >= MICA_BUILD && transparency_enabled()
}

fn color(kind: UIColorType) -> Option<Rgb> {
    UISettings::new()
        .and_then(|settings| settings.GetColorValue(kind))
        .map(|color| Rgb(color.R, color.G, color.B))
        .ok()
}

/// Reports changes of the accent color, the app theme or the transparency
/// effects while it lives.
pub struct ColorWatcher {
    settings: UISettings,
    colors: i64,
    effects: i64,
}

impl ColorWatcher {
    /// Calls `on_change` (on a background thread) whenever Windows colors change.
    pub fn new(on_change: impl Fn() + Send + Sync + 'static) -> anyhow::Result<Self> {
        let settings = UISettings::new().context("create UISettings")?;
        let handler = TypedEventHandler::<UISettings, IInspectable>::new(move |_, _| {
            on_change();
            Ok(())
        });
        let colors = settings
            .ColorValuesChanged(&handler)
            .context("subscribe to color changes")?;
        let effects = settings
            .AdvancedEffectsEnabledChanged(&handler)
            .context("subscribe to transparency changes")?;
        Ok(Self {
            settings,
            colors,
            effects,
        })
    }
}

impl Drop for ColorWatcher {
    fn drop(&mut self) {
        let _ = self.settings.RemoveColorValuesChanged(self.colors);
        let _ = self
            .settings
            .RemoveAdvancedEffectsEnabledChanged(self.effects);
    }
}

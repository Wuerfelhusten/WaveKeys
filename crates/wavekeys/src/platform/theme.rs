// Copyright (c) Modding Forge

//! Windows accent colors.

use windows::UI::ViewManagement::{UIColorType, UISettings};

/// RGB color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// The light accent shade Windows uses for controls in dark mode
/// (`AccentFillColorDefault`), e.g. the filled part of sliders.
pub fn accent_for_dark_mode() -> Rgb {
    color(UIColorType::AccentLight2).unwrap_or(Rgb(153, 235, 255))
}

fn color(kind: UIColorType) -> Option<Rgb> {
    UISettings::new()
        .and_then(|settings| settings.GetColorValue(kind))
        .map(|color| Rgb(color.R, color.G, color.B))
        .ok()
}

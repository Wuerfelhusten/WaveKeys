// Copyright (c) Modding Forge

//! Windows accent color.

use windows::UI::ViewManagement::{UIColorType, UISettings};

/// RGB color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// Default Windows accent blue, used when the setting cannot be read.
const FALLBACK: Rgb = Rgb(0, 120, 212);

/// The user's accent color.
pub fn accent() -> Rgb {
    UISettings::new()
        .and_then(|settings| settings.GetColorValue(UIColorType::Accent))
        .map_or(FALLBACK, |color| Rgb(color.R, color.G, color.B))
}

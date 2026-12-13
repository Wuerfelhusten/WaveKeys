// Copyright (c) Modding Forge

//! Overlay geometry. At default settings it matches the Windows 11 volume
//! flyout, measured pixel by pixel on a screenshot at 100 % scaling.

use wavekeys_core::OverlayConfig;

const WIDTH: f32 = 194.0;
const ROW_HEIGHT: f32 = 48.0;
/// Extra height for the name line above the slider.
const NAME_HEIGHT: f32 = 20.0;
const NAME_LEFT: f32 = 16.0;
const NAME_FONT: f32 = 12.0;
const ICON_CENTER: f32 = 21.0;
const ICON_SIZE: f32 = 16.0;
const RAIL_LEFT: f32 = 43.0;
const RAIL_HEIGHT: f32 = 4.0;
const VALUE_RIGHT: f32 = 179.0;
const VALUE_WIDTH: f32 = 22.0;
const VALUE_FONT: f32 = 14.0;
const GAP: f32 = 4.0;

/// A point in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// A rectangle in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub fn centered(center: Point, width: f32, height: f32) -> Self {
        Self {
            left: center.x - width / 2.0,
            top: center.y - height / 2.0,
            right: center.x + width / 2.0,
            bottom: center.y + height / 2.0,
        }
    }

    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn center(&self) -> Point {
        Point::new(
            f32::midpoint(self.left, self.right),
            f32::midpoint(self.top, self.bottom),
        )
    }

    #[must_use]
    pub fn offset(self, by: Point) -> Self {
        Self {
            left: self.left + by.x,
            top: self.top + by.y,
            right: self.right + by.x,
            bottom: self.bottom + by.y,
        }
    }

    fn scaled(self, factor: f32) -> Self {
        Self {
            left: self.left * factor,
            top: self.top * factor,
            right: self.right * factor,
            bottom: self.bottom * factor,
        }
    }
}

/// Overlay geometry in physical pixels for one configuration and DPI.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    /// Box for the speaker glyph or app icon.
    pub icon: Rect,
    /// Name text box, if names are shown.
    pub name: Option<Rect>,
    /// Slider rail.
    pub rail: Rect,
    /// Value text box; the text is right-aligned.
    pub value: Rect,
    pub icon_font_size: f32,
    pub value_font_size: f32,
    pub name_font_size: f32,
}

impl Layout {
    pub fn new(config: &OverlayConfig, dpi: u32) -> Self {
        let pixels = config.scale * dpi as f32 / 96.0;
        let name_height = if config.show_name { NAME_HEIGHT } else { 0.0 };
        let height = ROW_HEIGHT + name_height;
        let row = name_height + ROW_HEIGHT / 2.0;
        let icon_size = ICON_SIZE * config.icon_scale;
        let value_left = VALUE_RIGHT - VALUE_WIDTH * config.text_scale;
        let rail = Rect {
            left: RAIL_LEFT + (icon_size - ICON_SIZE) / 2.0,
            top: row - RAIL_HEIGHT / 2.0,
            right: value_left - GAP,
            bottom: row + RAIL_HEIGHT / 2.0,
        };
        Self {
            width: (WIDTH * pixels).round(),
            height: (height * pixels).round(),
            icon: Rect::centered(Point::new(ICON_CENTER, row), icon_size, icon_size).scaled(pixels),
            name: config.show_name.then(|| {
                Rect {
                    left: NAME_LEFT,
                    top: 6.0,
                    right: WIDTH - NAME_LEFT,
                    bottom: 6.0 + NAME_HEIGHT + 4.0,
                }
                .scaled(pixels)
            }),
            rail: rail.scaled(pixels),
            value: Rect {
                left: value_left - GAP,
                top: row - ROW_HEIGHT / 2.0,
                right: VALUE_RIGHT,
                bottom: row + ROW_HEIGHT / 2.0,
            }
            .scaled(pixels),
            icon_font_size: icon_size * pixels,
            value_font_size: VALUE_FONT * config.text_scale * pixels,
            name_font_size: NAME_FONT * config.text_scale * pixels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_matches_the_windows_flyout() {
        let layout = Layout::new(&OverlayConfig::default(), 96);
        assert_eq!((layout.width, layout.height), (194.0, 48.0));
        assert_eq!(layout.name, None);
        assert_eq!((layout.rail.left, layout.rail.right), (43.0, 153.0));
        assert_eq!((layout.rail.top, layout.rail.bottom), (22.0, 26.0));
        assert_eq!(layout.icon.center(), Point::new(21.0, 24.0));
    }

    #[test]
    fn layout_follows_display_scaling() {
        let layout = Layout::new(&OverlayConfig::default(), 120);
        assert_eq!((layout.width, layout.height), (243.0, 60.0));
        assert!((layout.value_font_size - 17.5).abs() < 1e-4);
    }

    #[test]
    fn the_name_line_adds_height_above_the_slider() {
        let config = OverlayConfig {
            show_name: true,
            ..OverlayConfig::default()
        };
        let layout = Layout::new(&config, 96);
        assert_eq!(layout.height, 68.0);
        assert!(layout.name.unwrap().bottom <= layout.rail.top);
    }

    #[test]
    fn larger_text_shortens_the_rail() {
        let config = OverlayConfig {
            text_scale: 1.5,
            ..OverlayConfig::default()
        };
        let layout = Layout::new(&config, 96);
        assert!(layout.rail.right < 153.0);
        assert!(layout.rail.right < layout.value.right);
    }
}

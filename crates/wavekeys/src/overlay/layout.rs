// Copyright (c) Modding Forge

//! Overlay geometry. Proportions match WaveKeys 1.x.

use wavekeys_core::OverlayConfig;

/// Width in layout units at 100 % scale.
const WIDTH: f32 = 430.0;
const HEIGHT_WITH_NAME: f32 = 112.0;
const HEIGHT_WITHOUT_NAME: f32 = 84.0;
/// Layout units per logical pixel at a user scale of 100 %.
const BASE_SCALE: f32 = 0.7;
/// Font size in layout units at a text scale of 100 %.
const BASE_FONT: f32 = 24.0;
const PADDING: f32 = 16.0;
const CONTENT_LEFT: f32 = 80.0;
const ICON_SIZE: f32 = 48.0;
const BAR_HEIGHT: f32 = 8.0;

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

    #[must_use]
    pub fn shift(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy)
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
    pub icon: Rect,
    /// Name text box, if names are shown.
    pub name: Option<Rect>,
    pub bar: Rect,
    pub percent: Rect,
    pub font_size: f32,
}

impl Layout {
    pub fn new(config: &OverlayConfig, dpi: u32) -> Self {
        let pixels = config.scale * BASE_SCALE * dpi as f32 / 96.0;
        let font = BASE_FONT * config.text_scale;
        let (height, icon_top, bar_top) = if config.show_name {
            (HEIGHT_WITH_NAME, 44.0, 66.0)
        } else {
            (HEIGHT_WITHOUT_NAME, 18.0, 38.0)
        };
        let slot = Rect {
            left: PADDING,
            top: icon_top,
            right: PADDING + ICON_SIZE,
            bottom: icon_top + ICON_SIZE,
        };
        let icon_size = ICON_SIZE * config.icon_scale;
        // Room for "100" at the chosen text size.
        let percent_width = (font * 2.4).max(58.0);
        let percent_left = WIDTH - PADDING / 2.0 - percent_width;
        let bar = Rect {
            left: CONTENT_LEFT,
            top: bar_top,
            right: percent_left - 12.0,
            bottom: bar_top + BAR_HEIGHT,
        };
        let bar_center = bar.center().y;
        Self {
            width: (WIDTH * pixels).round(),
            height: (height * pixels).round(),
            icon: Rect::centered(slot.center(), icon_size, icon_size).scaled(pixels),
            name: config.show_name.then(|| {
                Rect {
                    left: CONTENT_LEFT,
                    top: 8.0,
                    right: WIDTH - PADDING,
                    bottom: bar_top - 8.0,
                }
                .scaled(pixels)
            }),
            bar: bar.scaled(pixels),
            percent: Rect {
                left: percent_left,
                top: bar_center - font,
                right: WIDTH - PADDING / 2.0,
                bottom: bar_center + font,
            }
            .scaled(pixels),
            font_size: font * pixels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_matches_1x_size() {
        let layout = Layout::new(&OverlayConfig::default(), 96);
        assert_eq!((layout.width, layout.height), (301.0, 78.0));
        assert!(layout.name.is_some());
    }

    #[test]
    fn layout_scales_with_dpi_and_hides_the_name() {
        let config = OverlayConfig {
            show_name: false,
            ..OverlayConfig::default()
        };
        let layout = Layout::new(&config, 192);
        assert_eq!((layout.width, layout.height), (602.0, 118.0));
        assert_eq!(layout.name, None);
    }

    #[test]
    fn large_text_keeps_the_percentage_inside_the_window() {
        let config = OverlayConfig {
            text_scale: 1.5,
            ..OverlayConfig::default()
        };
        let layout = Layout::new(&config, 96);
        assert!(layout.percent.right <= layout.width);
        assert!(layout.bar.right < layout.percent.left);
        assert!(layout.bar.width() > 0.0);
    }
}

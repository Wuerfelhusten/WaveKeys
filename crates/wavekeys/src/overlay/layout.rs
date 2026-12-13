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
const CORNER_RADIUS: f32 = 8.0;
/// Transparent space around the card for the shadow and the fly animation.
const MARGIN: f32 = 24.0;
/// Extra hit area around the rail, so it is easy to grab.
const RAIL_GRAB: f32 = 8.0;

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

    pub fn contains(&self, point: Point) -> bool {
        (self.left..self.right).contains(&point.x) && (self.top..self.bottom).contains(&point.y)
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

/// Overlay geometry in physical pixels for one configuration and DPI. All
/// rectangles are relative to the window, which surrounds the card with a
/// transparent margin.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Window size.
    pub width: f32,
    pub height: f32,
    /// Transparent margin around the card.
    pub margin: f32,
    /// The visible flyout.
    pub card: Rect,
    pub corner_radius: f32,
    /// Clicking here toggles mute.
    pub icon_hit: Rect,
    /// Pressing and dragging here sets the level.
    pub rail_hit: Rect,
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
        let margin = (MARGIN * pixels).round();
        let card_width = (WIDTH * pixels).round();
        let card_height = (height * pixels).round();
        let shift = Point::new(margin, margin);
        let place = |rect: Rect| rect.scaled(pixels).offset(shift);
        Self {
            width: card_width + 2.0 * margin,
            height: card_height + 2.0 * margin,
            margin,
            card: Rect {
                left: margin,
                top: margin,
                right: margin + card_width,
                bottom: margin + card_height,
            },
            corner_radius: CORNER_RADIUS * pixels,
            icon_hit: place(Rect {
                left: 0.0,
                top: row - ROW_HEIGHT / 2.0,
                right: rail.left - RAIL_GRAB,
                bottom: row + ROW_HEIGHT / 2.0,
            }),
            rail_hit: place(Rect {
                left: rail.left - RAIL_GRAB,
                top: row - ROW_HEIGHT / 2.0,
                right: rail.right + RAIL_GRAB,
                bottom: row + ROW_HEIGHT / 2.0,
            }),
            icon: place(Rect::centered(
                Point::new(ICON_CENTER, row),
                icon_size,
                icon_size,
            )),
            name: config.show_name.then(|| {
                place(Rect {
                    left: NAME_LEFT,
                    top: 6.0,
                    right: WIDTH - NAME_LEFT,
                    bottom: 6.0 + NAME_HEIGHT + 4.0,
                })
            }),
            rail: place(rail),
            value: place(Rect {
                left: value_left - GAP,
                top: row - ROW_HEIGHT / 2.0,
                right: VALUE_RIGHT,
                bottom: row + ROW_HEIGHT / 2.0,
            }),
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
        let card = layout.card;
        assert_eq!((card.width(), card.height()), (194.0, 48.0));
        assert_eq!((layout.width, layout.height), (242.0, 96.0));
        assert_eq!(layout.name, None);
        assert_eq!(
            (layout.rail.left - card.left, layout.rail.right - card.left),
            (43.0, 153.0)
        );
        assert_eq!(
            (layout.rail.top - card.top, layout.rail.bottom - card.top),
            (22.0, 26.0)
        );
        assert_eq!(
            layout.icon.center(),
            Point::new(card.left + 21.0, card.top + 24.0)
        );
    }

    #[test]
    fn layout_follows_display_scaling() {
        let layout = Layout::new(&OverlayConfig::default(), 120);
        assert_eq!((layout.card.width(), layout.card.height()), (243.0, 60.0));
        assert!((layout.value_font_size - 17.5).abs() < 1e-4);
        assert!((layout.corner_radius - 10.0).abs() < 1e-4);
    }

    #[test]
    fn the_name_line_adds_height_above_the_slider() {
        let config = OverlayConfig {
            show_name: true,
            ..OverlayConfig::default()
        };
        let layout = Layout::new(&config, 96);
        assert_eq!(layout.card.height(), 68.0);
        assert!(layout.name.unwrap().bottom <= layout.rail.top);
    }

    #[test]
    fn larger_text_shortens_the_rail() {
        let config = OverlayConfig {
            text_scale: 1.5,
            ..OverlayConfig::default()
        };
        let layout = Layout::new(&config, 96);
        assert!(layout.rail.right - layout.card.left < 153.0);
        assert!(layout.rail.right < layout.value.right);
    }

    #[test]
    fn icon_and_rail_hit_areas_do_not_overlap() {
        let layout = Layout::new(&OverlayConfig::default(), 96);
        assert!(layout.icon_hit.right <= layout.rail_hit.left);
        assert!(layout.icon_hit.contains(layout.icon.center()));
        assert!(layout.rail_hit.contains(layout.rail.center()));
        assert!(layout.card.contains(layout.rail_hit.center()));
    }
}

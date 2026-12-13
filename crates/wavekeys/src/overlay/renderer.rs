// Copyright (c) Modding Forge

//! Draws the overlay with Direct2D into a DirectComposition surface, which
//! gives per-pixel alpha over the DWM backdrop.

use super::layout::{Layout, Point, Rect};
use crate::platform::{theme::Rgb, wide};
use base64::Engine as _;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    mem::ManuallyDrop,
};
use wavekeys_core::{Feedback, Icon};
use windows::{
    Win32::{
        Foundation::{HMODULE, HWND, POINT},
        Graphics::{
            Direct2D::{
                Common::{
                    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
                    D2D1_PIXEL_FORMAT,
                },
                D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE,
                D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
                D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
                D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory,
                ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Factory1, ID2D1SolidColorBrush,
            },
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D::D3D_DRIVER_TYPE_WARP,
            Direct3D11::{
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
                ID3D11Device,
            },
            DirectComposition::{
                DCompositionCreateDevice, IDCompositionDevice, IDCompositionSurface,
                IDCompositionTarget, IDCompositionVisual,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TRIMMING,
                DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
                DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
            },
            Dxgi::{
                Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM},
                IDXGIDevice, IDXGISurface,
            },
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
                WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
                WICDecodeMetadataCacheOnDemand,
            },
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{Interface, PCWSTR, Result, w},
};
use windows_numerics::Vector2;

/// Premultiplied BGRA pixels of the WaveKeys icon, rendered by `build.rs`.
const APP_ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/overlay-icon.bgra"));
const APP_ICON_SIZE: u32 = 128;
const SYSTEM_FONT_FAMILY: &str = "Segoe UI";

const WHITE: D2D1_COLOR_F = color(255, 255, 255, 1.0);
const TRACK: D2D1_COLOR_F = color(255, 255, 255, 0.22);
const MUTE_RED: D2D1_COLOR_F = color(244, 67, 54, 1.0);
const MUTE_OUTLINE: D2D1_COLOR_F = color(37, 37, 37, 1.0);

/// What to draw.
pub struct Scene<'a> {
    /// Content.
    pub feedback: &'a Feedback,
    /// Geometry and font sizes in physical pixels.
    pub layout: &'a Layout,
    /// Font family, or `None` for the Windows UI font.
    pub font: Option<&'a str>,
    /// Level bar color.
    pub accent: Rgb,
}

struct Surface {
    handle: IDCompositionSurface,
    width: u32,
    height: u32,
}

/// Direct2D/DirectComposition resources bound to the overlay window.
pub struct Renderer {
    context: ID2D1DeviceContext,
    composition: IDCompositionDevice,
    _target: IDCompositionTarget,
    visual: IDCompositionVisual,
    surface: Option<Surface>,
    dwrite: IDWriteFactory,
    wic: IWICImagingFactory,
    app_icon: Option<ID2D1Bitmap1>,
    channel_icon: Option<(u64, ID2D1Bitmap1)>,
}

impl Renderer {
    /// Creates the device chain and binds it to `window`.
    pub fn new(window: HWND) -> Result<Self> {
        let d3d = create_d3d_device()?;
        let dxgi: IDXGIDevice = d3d.cast()?;
        // SAFETY: plain factory and device creation from a valid DXGI device.
        unsafe {
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let context = factory
                .CreateDevice(&dxgi)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            // ClearType needs an opaque target; the overlay is transparent.
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let composition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = composition.CreateTargetForHwnd(window, true)?;
            let visual = composition.CreateVisual()?;
            target.SetRoot(&visual)?;
            Ok(Self {
                context,
                composition,
                _target: target,
                visual,
                surface: None,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
                app_icon: None,
                channel_icon: None,
            })
        }
    }

    /// Draws `scene` and commits it to the screen.
    pub fn draw(&mut self, scene: &Scene<'_>) -> Result<()> {
        let (width, height) = (scene.layout.width as u32, scene.layout.height as u32);
        let surface = self.surface_of(width, height)?.clone();
        let mut offset = POINT::default();
        // SAFETY: the surface belongs to `self.composition`; drawing happens
        // between BeginDraw and EndDraw on this thread only.
        unsafe {
            let dxgi_surface: IDXGISurface = surface.BeginDraw(None, &raw mut offset)?;
            let properties =
                bitmap_properties(D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW);
            let target = self
                .context
                .CreateBitmapFromDxgiSurface(&dxgi_surface, Some(&raw const properties))?;
            self.context.SetTarget(&target);
            self.context.BeginDraw();
            let transparent = color(0, 0, 0, 0.0);
            self.context.Clear(Some(&raw const transparent));
            let origin = Point::new(offset.x as f32, offset.y as f32);
            let painted = self.paint(scene, origin);
            let finished = self.context.EndDraw(None, None);
            self.context.SetTarget(None);
            surface.EndDraw()?;
            painted?;
            finished?;
            self.composition.Commit()
        }
    }

    fn surface_of(&mut self, width: u32, height: u32) -> Result<&IDCompositionSurface> {
        let reusable = self
            .surface
            .as_ref()
            .is_some_and(|current| current.width == width && current.height == height);
        if !reusable {
            // SAFETY: creates a surface on our composition device and attaches it.
            let surface = unsafe {
                let surface = self.composition.CreateSurface(
                    width,
                    height,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_ALPHA_MODE_PREMULTIPLIED,
                )?;
                self.visual.SetContent(&surface)?;
                surface
            };
            self.surface = Some(Surface {
                handle: surface,
                width,
                height,
            });
        }
        Ok(&self
            .surface
            .as_ref()
            .expect("surface was just created")
            .handle)
    }

    fn paint(&mut self, scene: &Scene<'_>, origin: Point) -> Result<()> {
        let layout = scene.layout;
        let feedback = scene.feedback;
        let white = self.brush(WHITE)?;

        let icon = layout.icon.offset(origin);
        self.paint_icon(&feedback.icon, icon, scene.accent)?;
        if feedback.muted {
            self.paint_muted(icon)?;
        }

        let family = scene.font.unwrap_or(SYSTEM_FONT_FAMILY);
        if let Some(name_box) = layout.name {
            let format = self.text_format(family, layout.font_size, false)?;
            self.text(&feedback.name, &format, name_box.offset(origin), &white);
        }

        let track = layout.bar.offset(origin);
        let radius = track.height() / 2.0;
        // SAFETY: drawing calls on an active BeginDraw.
        unsafe {
            self.context
                .FillRoundedRectangle(&rounded(track, radius), &self.brush(TRACK)?);
            let filled = Rect {
                right: track.left + track.width() * (feedback.percent / 100.0).clamp(0.0, 1.0),
                ..track
            };
            if filled.width() > 0.5 {
                let Rgb(r, g, b) = scene.accent;
                self.context.FillRoundedRectangle(
                    &rounded(filled, radius),
                    &self.brush(color(r, g, b, 1.0))?,
                );
            }
        }
        let format = self.text_format(family, layout.font_size, true)?;
        self.text(
            &format!("{:.0}", feedback.percent),
            &format,
            layout.percent.offset(origin),
            &white,
        );
        Ok(())
    }

    fn paint_icon(&mut self, icon: &Icon, area: Rect, accent: Rgb) -> Result<()> {
        let unit = area.width() / 48.0;
        let center = area.center();
        let white = self.brush(WHITE)?;
        let Rgb(r, g, b) = accent;
        let accent = self.brush(color(r, g, b, 1.0))?;
        // SAFETY: drawing calls on an active BeginDraw.
        unsafe {
            match icon {
                Icon::Named(name) if name.eq_ignore_ascii_case("stream") => {
                    self.context
                        .FillEllipse(&circle(center, 4.0 * unit), &accent);
                    for radius in [11.0, 19.0] {
                        self.context.DrawEllipse(
                            &circle(center, radius * unit),
                            &white,
                            2.3 * unit,
                            None,
                        );
                    }
                }
                Icon::Named(name) if name.eq_ignore_ascii_case("group") => {
                    self.context
                        .FillEllipse(&circle(center.shift(0.0, -8.0 * unit), 6.0 * unit), &accent);
                    for side in [-12.0, 12.0] {
                        self.context.FillEllipse(
                            &circle(center.shift(side * unit, -3.0 * unit), 4.5 * unit),
                            &white,
                        );
                    }
                    let body =
                        Rect::centered(center.shift(0.0, 10.0 * unit), 34.0 * unit, 13.0 * unit);
                    self.context
                        .FillRoundedRectangle(&rounded(body, 7.0 * unit), &accent);
                }
                Icon::Named(_) => {
                    // Headphones: head band and two ear cups.
                    self.context.DrawEllipse(
                        &circle(center, 15.0 * unit),
                        &white,
                        2.3 * unit,
                        None,
                    );
                    for (left, right) in [(5.0, 13.0), (35.0, 43.0)] {
                        let cup = Rect {
                            left: area.left + left * unit,
                            top: center.y,
                            right: area.left + right * unit,
                            bottom: area.bottom - 5.0 * unit,
                        };
                        self.context
                            .FillRoundedRectangle(&rounded(cup, 3.0 * unit), &white);
                    }
                }
                Icon::Png(encoded) => {
                    let bitmap = match self.channel_bitmap(encoded) {
                        Some(bitmap) => bitmap,
                        None => self.app_bitmap()?,
                    };
                    self.bitmap(&bitmap, area);
                }
                Icon::App => {
                    let bitmap = self.app_bitmap()?;
                    self.bitmap(&bitmap, area);
                }
            }
        }
        Ok(())
    }

    fn paint_muted(&self, icon: Rect) -> Result<()> {
        let size = icon.width().min(icon.height()) * 0.62;
        let cross = Rect::centered(icon.center(), size, size);
        let outline = self.brush(MUTE_OUTLINE)?;
        let red = self.brush(MUTE_RED)?;
        let lines = [
            (
                Point::new(cross.left, cross.top),
                Point::new(cross.right, cross.bottom),
            ),
            (
                Point::new(cross.right, cross.top),
                Point::new(cross.left, cross.bottom),
            ),
        ];
        for (brush, width) in [
            (&outline, (size * 0.20).clamp(4.0, 8.0)),
            (&red, (size * 0.13).clamp(3.0, 6.0)),
        ] {
            for (start, end) in lines {
                // SAFETY: drawing call on an active BeginDraw.
                unsafe {
                    self.context
                        .DrawLine(start.into(), end.into(), brush, width, None);
                };
            }
        }
        Ok(())
    }

    fn text(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        area: Rect,
        brush: &ID2D1SolidColorBrush,
    ) {
        let text: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: drawing call on an active BeginDraw.
        unsafe {
            self.context.DrawText(
                &text,
                format,
                &area.into(),
                brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn text_format(&self, family: &str, size: f32, bold: bool) -> Result<IDWriteTextFormat> {
        let family = wide(family);
        let weight = if bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        // SAFETY: strings are NUL-terminated; DirectWrite falls back for
        // unknown families.
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(&format)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            format.SetTrimming(&raw const trimming, &ellipsis)?;
            Ok(format)
        }
    }

    fn brush(&self, color: D2D1_COLOR_F) -> Result<ID2D1SolidColorBrush> {
        // SAFETY: plain resource creation on our device context.
        unsafe { self.context.CreateSolidColorBrush(&raw const color, None) }
    }

    fn bitmap(&self, bitmap: &ID2D1Bitmap1, area: Rect) {
        let destination = D2D_RECT_F::from(area);
        // SAFETY: drawing call on an active BeginDraw.
        unsafe {
            self.context.DrawBitmap(
                bitmap,
                Some(&raw const destination),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        }
    }

    fn app_bitmap(&mut self) -> Result<ID2D1Bitmap1> {
        if let Some(bitmap) = &self.app_icon {
            return Ok(bitmap.clone());
        }
        let properties = bitmap_properties(D2D1_BITMAP_OPTIONS_NONE);
        // SAFETY: `APP_ICON` holds `APP_ICON_SIZE`² premultiplied BGRA pixels.
        let bitmap = unsafe {
            self.context.CreateBitmap(
                D2D_SIZE_U {
                    width: APP_ICON_SIZE,
                    height: APP_ICON_SIZE,
                },
                Some(APP_ICON.as_ptr().cast()),
                APP_ICON_SIZE * 4,
                &raw const properties,
            )
        }?;
        self.app_icon = Some(bitmap.clone());
        Ok(bitmap)
    }

    /// Decodes a channel's base64 PNG, caching the last one.
    fn channel_bitmap(&mut self, encoded: &str) -> Option<ID2D1Bitmap1> {
        let mut hasher = DefaultHasher::new();
        encoded.hash(&mut hasher);
        let key = hasher.finish();
        if let Some((cached, bitmap)) = &self.channel_icon
            && *cached == key
        {
            return Some(bitmap.clone());
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded.trim())
            .ok()?;
        let bitmap = self
            .decode_png(&bytes)
            .inspect_err(|error| tracing::debug!(%error, "could not decode channel icon"))
            .ok()?;
        self.channel_icon = Some((key, bitmap.clone()));
        Some(bitmap)
    }

    fn decode_png(&self, bytes: &[u8]) -> Result<ID2D1Bitmap1> {
        // SAFETY: WIC decodes from `bytes`, which outlives the stream.
        unsafe {
            let stream = self.wic.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = self.wic.CreateDecoderFromStream(
                &stream,
                std::ptr::null(),
                WICDecodeMetadataCacheOnDemand,
            )?;
            let converter = self.wic.CreateFormatConverter()?;
            converter.Initialize(
                &decoder.GetFrame(0)?,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeMedianCut,
            )?;
            self.context.CreateBitmapFromWicBitmap(&converter, None)
        }
    }
}

fn create_d3d_device() -> Result<ID3D11Device> {
    let mut device = None;
    // Hardware first, WARP (software) when no usable GPU driver exists.
    let mut result = Ok(());
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        // SAFETY: `device` receives the created device.
        result = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                None,
            )
        };
        if result.is_ok() {
            break;
        }
    }
    result?;
    device.ok_or_else(windows::core::Error::empty)
}

fn bitmap_properties(
    options: windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS,
) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: options,
        colorContext: ManuallyDrop::new(None),
    }
}

const fn color(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

fn circle(center: Point, radius: f32) -> D2D1_ELLIPSE {
    D2D1_ELLIPSE {
        point: center.into(),
        radiusX: radius,
        radiusY: radius,
    }
}

fn rounded(rect: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: rect.into(),
        radiusX: radius,
        radiusY: radius,
    }
}

impl From<Point> for Vector2 {
    fn from(point: Point) -> Self {
        Self {
            x: point.x,
            y: point.y,
        }
    }
}

impl From<Rect> for D2D_RECT_F {
    fn from(rect: Rect) -> Self {
        Self {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}

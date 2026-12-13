// Copyright (c) Modding Forge

//! Draws the overlay like the Windows 11 volume flyout with
//! Windows.UI.Composition:
//!
//! - a soft drop shadow (Direct2D shadow effect) in the transparent margin,
//! - the card: blurred desktop wallpaper with the Mica tint, rounded through an
//!   rounded clip (the hairline border covers its edge); unlike the DWM backdrop this also works for a window
//!   that is never activated,
//! - the content (icon, slider, level) drawn with Direct2D on top.
//!
//! Showing and hiding fly the whole tree up and down while fading, on the
//! compositor thread, without waking this process.

use super::{
    layout::{Layout, Point, Rect},
    material::{self, Material},
};
use crate::platform::{
    theme::{self, Rgb},
    wide,
};
use base64::Engine as _;
use std::{
    cell::OnceCell,
    hash::{DefaultHasher, Hash, Hasher},
    time::Duration,
};
use wavekeys_core::{Feedback, Icon};
use windows::{
    Foundation::{Size, TimeSpan},
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    System::DispatcherQueueController,
    UI::{
        Color,
        Composition::{
            CompositionBrush, CompositionDrawingSurface, CompositionEasingFunction,
            CompositionGraphicsDevice, CompositionRoundedRectangleGeometry,
            CompositionSurfaceBrush, Compositor, ContainerVisual, Desktop::DesktopWindowTarget,
        },
    },
    Win32::{
        Foundation::{HMODULE, HWND, POINT},
        Graphics::{
            Direct2D::{
                CLSID_D2D1Shadow,
                Common::{D2D_RECT_F, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER},
                D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_NONE,
                D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                D2D1_INTERPOLATION_MODE_LINEAR, D2D1_PROPERTY_TYPE_FLOAT,
                D2D1_PROPERTY_TYPE_VECTOR4, D2D1_ROUNDED_RECT,
                D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION, D2D1_SHADOW_PROP_COLOR,
                D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Bitmap1,
                ID2D1DeviceContext, ID2D1Factory1, ID2D1Image, ID2D1SolidColorBrush,
            },
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::{
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
                ID3D11Device,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT,
                DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
                DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
                DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
            },
            Dxgi::IDXGIDevice,
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
                WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
                WICDecodeMetadataCacheOnDemand,
            },
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            WinRT::{
                Composition::{
                    ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop,
                    ICompositorInterop,
                },
                CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
                DispatcherQueueOptions,
            },
        },
    },
    core::{HSTRING, Interface, PCWSTR, Result, w},
};
use windows_numerics::{Vector2, Vector3};

/// Text font of the Windows shell.
const SYSTEM_FONT_FAMILY: &str = "Segoe UI Variable Text";
/// Icon fonts: Windows 11, then Windows 10.
const ICON_FONTS: [&str; 2] = ["Segoe Fluent Icons", "Segoe MDL2 Assets"];
const GLYPH_MUTE: char = '\u{E74F}';
const GLYPH_VOLUME: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];

// Fluent dark theme colors.
const TEXT: D2D1_COLOR_F = color(255, 255, 255, 1.0);
/// `ControlStrongFillColorDefault`: the empty part of the rail.
const RAIL: D2D1_COLOR_F = color(255, 255, 255, 0.545);
/// The dark hairline around the flyout.
const BORDER: D2D1_COLOR_F = color(0, 0, 0, 0.25);
/// Mica's fallback without the wallpaper brush (Windows 10, transparency
/// effects off).
const MICA_FALLBACK: Color = Color {
    A: 255,
    R: 32,
    G: 32,
    B: 32,
};

// Shadow, in logical pixels, fitted to the flyout: faint, slightly below.
const SHADOW_BLUR: f32 = 4.0;
const SHADOW_OFFSET: f32 = 3.0;
const SHADOW_OPACITY: f32 = 0.3;

// Fly animation: a short rise with deceleration, a faster fall with acceleration.
const FLY_DISTANCE: f32 = 16.0;
const FLY_IN: Duration = Duration::from_millis(250);
const FLY_OUT: Duration = Duration::from_millis(150);
/// Duration of the hide animation; hide the window afterwards.
pub const HIDE_DURATION: Duration = FLY_OUT;

thread_local! {
    /// Windows.UI.Composition needs a dispatcher queue on the UI thread; one
    /// per thread, kept for the lifetime of the process.
    static DISPATCHER: OnceCell<DispatcherQueueController> = const { OnceCell::new() };
}

/// What to draw.
pub struct Scene<'a> {
    /// Content.
    pub feedback: &'a Feedback,
    /// Geometry and font sizes in physical pixels.
    pub layout: &'a Layout,
    /// Text font family, or `None` for the Windows UI font.
    pub font: Option<&'a str>,
    /// Fill color of the slider.
    pub accent: Rgb,
}

/// One drawing surface and the brush showing it.
struct Layer {
    brush: CompositionSurfaceBrush,
    surface: Option<(CompositionDrawingSurface, u32, u32)>,
}

/// Composition and Direct2D resources bound to the overlay window.
pub struct Renderer {
    /// Creates device resources; drawing uses the context of each surface draw.
    context: ID2D1DeviceContext,
    compositor: Compositor,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    card: ContainerVisual,
    graphics: CompositionGraphicsDevice,
    shadow: Layer,
    /// Rounded outline of the card, used as its clip.
    outline: CompositionRoundedRectangleGeometry,
    content: Layer,
    /// Card geometry the shadow was drawn for.
    shape: Option<(Rect, f32, u32)>,
    dwrite: IDWriteFactory,
    wic: IWICImagingFactory,
    icon_font: &'static str,
    channel_icon: Option<(u64, ID2D1Bitmap1)>,
}

impl Renderer {
    /// Creates the device chain and the visual tree of `window`.
    pub fn new(window: HWND) -> Result<Self> {
        ensure_dispatcher_queue()?;
        let d3d = create_d3d_device()?;
        let dxgi: IDXGIDevice = d3d.cast()?;
        // SAFETY: plain factory and device creation from a valid DXGI device;
        // the composition target is created for our own window.
        unsafe {
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let device = factory.CreateDevice(&dxgi)?;
            let context = device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;

            let compositor = Compositor::new()?;
            let target = compositor
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(window, true)?;
            let graphics = compositor
                .cast::<ICompositorInterop>()?
                .CreateGraphicsDevice(&device)?;

            let full = Vector2 { x: 1.0, y: 1.0 };
            let root = compositor.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            let layers = root.Children()?;

            let shadow = compositor.CreateSurfaceBrush()?;
            let shadow_visual = compositor.CreateSpriteVisual()?;
            shadow_visual.SetRelativeSizeAdjustment(full)?;
            shadow_visual.SetBrush(&shadow)?;
            layers.InsertAtTop(&shadow_visual)?;

            // Card: Mica from the blurred wallpaper, clipped to the rounded card.
            let card = compositor.CreateContainerVisual()?;
            layers.InsertAtTop(&card)?;
            let outline = compositor.CreateRoundedRectangleGeometry()?;
            card.SetClip(&compositor.CreateGeometricClipWithGeometry(&outline)?)?;
            let backdrop = compositor.CreateSpriteVisual()?;
            backdrop.SetRelativeSizeAdjustment(full)?;
            backdrop.SetBrush(&card_background(&compositor)?)?;
            card.Children()?.InsertAtTop(&backdrop)?;

            let content_brush = compositor.CreateSurfaceBrush()?;
            let content_visual = compositor.CreateSpriteVisual()?;
            content_visual.SetRelativeSizeAdjustment(full)?;
            content_visual.SetBrush(&content_brush)?;
            layers.InsertAtTop(&content_visual)?;

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let icon_font = installed_icon_font(&dwrite);
            Ok(Self {
                context,
                compositor,
                _target: target,
                root,
                card,
                graphics,
                shadow: Layer::new(shadow),
                outline,
                content: Layer::new(content_brush),
                shape: None,
                dwrite,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
                icon_font,
                channel_icon: None,
            })
        }
    }

    /// Draws `scene`; the compositor shows it with its next frame.
    pub fn draw(&mut self, scene: &Scene<'_>, dpi: u32) -> Result<()> {
        let layout = scene.layout;
        let size = |width: f32, height: f32| Vector2 {
            x: width,
            y: height,
        };
        self.root.SetSize(size(layout.width, layout.height))?;
        let card = layout.card;
        self.card.SetOffset(Vector3 {
            x: card.left,
            y: card.top,
            z: 0.0,
        })?;
        self.card.SetSize(size(card.width(), card.height()))?;

        let shape = (card, layout.corner_radius, dpi);
        if self.shape != Some(shape) {
            let scale = dpi as f32 / 96.0;
            let window = (layout.width as u32, layout.height as u32);
            self.draw_layer(Which::Shadow, window, |renderer, origin| {
                renderer.paint_shadow(card.offset(origin), layout.corner_radius, scale)
            })?;
            self.outline.SetSize(size(card.width(), card.height()))?;
            let radius = layout.corner_radius;
            self.outline.SetCornerRadius(Vector2 {
                x: radius,
                y: radius,
            })?;
            self.shape = Some(shape);
        }
        self.draw_layer(
            Which::Content,
            (layout.width as u32, layout.height as u32),
            |renderer, origin| renderer.paint(scene, origin),
        )
    }

    /// Fades in while rising from slightly below.
    pub fn fly_in(&self, scale: f32) -> Result<()> {
        self.animate(
            FLY_DISTANCE * scale,
            0.0,
            0.0,
            1.0,
            FLY_IN,
            (0.1, 0.9, 0.2, 1.0),
        )
    }

    /// Fades out while sinking; hide the window after [`HIDE_DURATION`].
    pub fn fly_out(&self, scale: f32) -> Result<()> {
        self.animate(
            0.0,
            FLY_DISTANCE * scale,
            1.0,
            0.0,
            FLY_OUT,
            (0.7, 0.0, 1.0, 0.5),
        )
    }

    /// Shows the content at rest, without animation (preview).
    pub fn settle(&self) -> Result<()> {
        self.root.StopAnimation(&HSTRING::from("Offset"))?;
        self.root.StopAnimation(&HSTRING::from("Opacity"))?;
        self.root.SetOffset(Vector3::zero())?;
        self.root.SetOpacity(1.0)
    }

    fn animate(
        &self,
        from_y: f32,
        to_y: f32,
        from_opacity: f32,
        to_opacity: f32,
        duration: Duration,
        (x1, y1, x2, y2): (f32, f32, f32, f32),
    ) -> Result<()> {
        let easing: CompositionEasingFunction = self
            .compositor
            .CreateCubicBezierEasingFunction(Vector2 { x: x1, y: y1 }, Vector2 { x: x2, y: y2 })?
            .cast()?;
        let span = TimeSpan {
            duration: (duration.as_nanos() / 100) as i64,
        };
        let offset = self.compositor.CreateVector3KeyFrameAnimation()?;
        offset.InsertKeyFrame(
            0.0,
            Vector3 {
                x: 0.0,
                y: from_y,
                z: 0.0,
            },
        )?;
        offset.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 {
                x: 0.0,
                y: to_y,
                z: 0.0,
            },
            &easing,
        )?;
        offset.SetDuration(span)?;
        let opacity = self.compositor.CreateScalarKeyFrameAnimation()?;
        opacity.InsertKeyFrame(0.0, from_opacity)?;
        opacity.InsertKeyFrameWithEasingFunction(1.0, to_opacity, &easing)?;
        opacity.SetDuration(span)?;
        self.root
            .StartAnimation(&HSTRING::from("Offset"), &offset)?;
        self.root
            .StartAnimation(&HSTRING::from("Opacity"), &opacity)
    }

    /// Draws one layer's surface (resized as needed) with `paint`.
    fn draw_layer(
        &mut self,
        which: Which,
        (width, height): (u32, u32),
        paint: impl FnOnce(&mut Self, Point) -> Result<()>,
    ) -> Result<()> {
        let layer = match which {
            Which::Shadow => &mut self.shadow,
            Which::Content => &mut self.content,
        };
        let surface = match &layer.surface {
            Some((surface, w, h)) if (*w, *h) == (width, height) => surface.clone(),
            _ => {
                let surface = self.graphics.CreateDrawingSurface(
                    Size {
                        Width: width as f32,
                        Height: height as f32,
                    },
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    DirectXAlphaMode::Premultiplied,
                )?;
                layer.brush.SetSurface(&surface)?;
                layer.surface = Some((surface.clone(), width, height));
                surface
            }
        };
        let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
        let mut offset = POINT::default();
        // SAFETY: the surface belongs to our graphics device; BeginDraw returns
        // a context that is valid until EndDraw on this thread.
        unsafe {
            let drawing: ID2D1DeviceContext = interop.BeginDraw(None, &raw mut offset)?;
            // ClearType needs an opaque target; the overlay is transparent.
            drawing.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let transparent = color(0, 0, 0, 0.0);
            drawing.Clear(Some(&raw const transparent));
            let resources = std::mem::replace(&mut self.context, drawing);
            let painted = paint(self, Point::new(offset.x as f32, offset.y as f32));
            self.context = resources;
            interop.EndDraw()?;
            painted
        }
    }

    /// Soft shadow of the card: the card shape, blurred and shifted down.
    fn paint_shadow(&mut self, card: Rect, radius: f32, scale: f32) -> Result<()> {
        // SAFETY: the shape is recorded into a command list (switching the
        // target of the active context and back), then drawn through the
        // shadow effect.
        unsafe {
            let target = self.context.GetTarget()?;
            let shape = self.context.CreateCommandList()?;
            self.context.SetTarget(&shape);
            let opaque = self.brush(color(0, 0, 0, 1.0))?;
            self.context
                .FillRoundedRectangle(&rounded(card, radius), &opaque);
            self.context.SetTarget(&target);
            shape.Close()?;

            let effect = self.context.CreateEffect(&CLSID_D2D1Shadow)?;
            effect.SetInput(0, &shape.cast::<ID2D1Image>()?, true);
            effect.SetValue(
                D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32,
                D2D1_PROPERTY_TYPE_FLOAT,
                &(SHADOW_BLUR * scale).to_le_bytes(),
            )?;
            let shadow_color: Vec<u8> = [0.0f32, 0.0, 0.0, SHADOW_OPACITY]
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect();
            effect.SetValue(
                D2D1_SHADOW_PROP_COLOR.0 as u32,
                D2D1_PROPERTY_TYPE_VECTOR4,
                &shadow_color,
            )?;
            let offset = Vector2 {
                x: 0.0,
                y: (SHADOW_OFFSET * scale).round(),
            };
            self.context.DrawImage(
                &effect.GetOutput()?,
                Some(&raw const offset),
                None,
                D2D1_INTERPOLATION_MODE_LINEAR,
                D2D1_COMPOSITE_MODE_SOURCE_OVER,
            );
        }
        Ok(())
    }

    fn paint(&mut self, scene: &Scene<'_>, origin: Point) -> Result<()> {
        let layout = scene.layout;
        let feedback = scene.feedback;
        let text = self.brush(TEXT)?;
        let Rgb(r, g, b) = scene.accent;
        let accent = self.brush(color(r, g, b, 1.0))?;
        let family = scene.font.unwrap_or(SYSTEM_FONT_FAMILY);

        // Hairline border just inside the card edge.
        let card = layout.card.offset(origin);
        let edge = Rect {
            left: card.left + 0.5,
            top: card.top + 0.5,
            right: card.right - 0.5,
            bottom: card.bottom - 0.5,
        };
        // SAFETY: drawing call on an active BeginDraw.
        unsafe {
            self.context.DrawRoundedRectangle(
                &rounded(edge, layout.corner_radius - 0.5),
                &self.brush(BORDER)?,
                1.0,
                None,
            );
        }

        // Icon: the app icon only in the detailed style with a name, like the
        // per-app entries of the Windows volume mixer; otherwise the speaker.
        let icon = layout.icon.offset(origin);
        let bitmap = match &feedback.icon {
            Icon::Png(encoded) if layout.name.is_some() => self.channel_bitmap(encoded),
            _ => None,
        };
        if let Some(bitmap) = bitmap {
            self.bitmap(&bitmap, icon);
        } else {
            let format = self.text_format(
                self.icon_font,
                layout.icon_font_size,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let glyph = speaker_glyph(feedback.percent, feedback.muted).to_string();
            // Generous box: the glyph is centered, its own bounds are slightly wider.
            let area = Rect::centered(icon.center(), icon.width() * 2.0, icon.height() * 2.0);
            self.text(&glyph, &format, area, &text);
        }

        if let Some(name) = layout.name {
            let format =
                self.text_format(family, layout.name_font_size, DWRITE_TEXT_ALIGNMENT_LEADING)?;
            self.text(&feedback.name, &format, name.offset(origin), &text);
        }

        // Slider like the flyout at rest: rail and filled part, no thumb.
        let rail = snap(layout.rail.offset(origin));
        let radius = rail.height() / 2.0;
        let fraction = (feedback.percent / 100.0).clamp(0.0, 1.0);
        let filled_right = rail.left + rail.width() * fraction;
        // SAFETY: drawing calls on an active BeginDraw.
        unsafe {
            self.context
                .FillRoundedRectangle(&rounded(rail, radius), &self.brush(RAIL)?);
            let filled = Rect {
                right: filled_right,
                ..rail
            };
            if filled.width() > 0.0 {
                self.context
                    .FillRoundedRectangle(&rounded(filled, radius), &accent);
            }
        }

        let format = self.text_format(
            family,
            layout.value_font_size,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
        )?;
        self.text(
            &format!("{:.0}", feedback.percent),
            &format,
            layout.value.offset(origin),
            &text,
        );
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

    fn text_format(
        &self,
        family: &str,
        size: f32,
        alignment: DWRITE_TEXT_ALIGNMENT,
    ) -> Result<IDWriteTextFormat> {
        let family = wide(family);
        // SAFETY: strings are NUL-terminated; DirectWrite falls back for
        // unknown families.
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            format.SetTextAlignment(alignment)?;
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

/// Creates the dispatcher queue Windows.UI.Composition needs on this thread.
fn ensure_dispatcher_queue() -> Result<()> {
    DISPATCHER.with(|cell| {
        if cell.get().is_some() {
            return Ok(());
        }
        let options = DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        // SAFETY: creates a queue bound to the message loop of this (UI) thread.
        let controller = unsafe { CreateDispatcherQueueController(options) }?;
        let _ = cell.set(controller);
        Ok(())
    })
}

/// Speaker glyph with as many sound waves as the Windows flyout shows.
fn speaker_glyph(percent: f32, muted: bool) -> char {
    if muted {
        return GLYPH_MUTE;
    }
    match percent {
        level if level <= 0.0 => GLYPH_VOLUME[0],
        level if level < 34.0 => GLYPH_VOLUME[1],
        level if level < 67.0 => GLYPH_VOLUME[2],
        _ => GLYPH_VOLUME[3],
    }
}

fn installed_icon_font(dwrite: &IDWriteFactory) -> &'static str {
    let mut collection: Option<IDWriteFontCollection> = None;
    // SAFETY: `collection` receives the system font collection.
    if unsafe { dwrite.GetSystemFontCollection(&raw mut collection, false) }.is_err() {
        return ICON_FONTS[0];
    }
    let Some(collection) = collection else {
        return ICON_FONTS[0];
    };
    ICON_FONTS
        .into_iter()
        .find(|family| {
            let name = wide(family);
            let (mut index, mut exists) = (0, false.into());
            // SAFETY: `name` is NUL-terminated; out parameters are valid.
            unsafe {
                collection.FindFamilyName(PCWSTR(name.as_ptr()), &raw mut index, &raw mut exists)
            }
            .is_ok()
                && exists.as_bool()
        })
        .unwrap_or(ICON_FONTS[0])
}

/// Aligns a rectangle to whole device pixels so thin shapes stay sharp.
fn snap(rect: Rect) -> Rect {
    Rect {
        left: rect.left.round(),
        top: rect.top.round(),
        right: rect.right.round(),
        bottom: rect.bottom.round(),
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
        match &result {
            Ok(()) => {
                tracing::info!(
                    software = driver == D3D_DRIVER_TYPE_WARP,
                    "overlay graphics device created"
                );
                break;
            }
            Err(error) => tracing::warn!(%error, ?driver, "overlay graphics device failed"),
        }
    }
    result?;
    device.ok_or_else(windows::core::Error::empty)
}

const fn color(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

fn rounded(rect: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: rect.into(),
        radiusX: radius,
        radiusY: radius,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaker_waves_follow_the_level() {
        assert_eq!(speaker_glyph(0.0, false), GLYPH_VOLUME[0]);
        assert_eq!(speaker_glyph(20.0, false), GLYPH_VOLUME[1]);
        assert_eq!(speaker_glyph(50.0, false), GLYPH_VOLUME[2]);
        assert_eq!(speaker_glyph(100.0, false), GLYPH_VOLUME[3]);
        assert_eq!(speaker_glyph(100.0, true), GLYPH_MUTE);
    }
}

#[derive(Clone, Copy)]
enum Which {
    Shadow,
    Content,
}

impl Layer {
    fn new(brush: CompositionSurfaceBrush) -> Self {
        Self {
            brush,
            surface: None,
        }
    }
}

/// The card's background, like the Windows flyout: Acrylic of what is behind
/// the overlay. Falls back to Mica from the blurred wallpaper, then to the
/// opaque color, which Windows also uses without transparency effects.
fn card_background(compositor: &Compositor) -> Result<CompositionBrush> {
    let opaque = || -> Result<CompositionBrush> {
        compositor.CreateColorBrushWithColor(MICA_FALLBACK)?.cast()
    };
    if !theme::transparency_enabled() {
        tracing::info!("transparency effects are off; the overlay is opaque");
        return opaque();
    }
    let with = |material: &Material, backdrop: Result<CompositionBrush>| {
        backdrop.and_then(|backdrop| material.brush(compositor, &backdrop))
    };
    let behind = compositor
        .CreateHostBackdropBrush()
        .and_then(|brush| brush.cast());
    match with(&material::FLYOUT_ACRYLIC, behind) {
        Ok(brush) => {
            tracing::info!("overlay background: Acrylic of what is behind it");
            return brush.cast();
        }
        Err(error) => tracing::warn!(%error, "no Acrylic for the overlay; trying Mica"),
    }
    let wallpaper = compositor
        .TryCreateBlurredWallpaperBackdropBrush()
        .and_then(|brush| brush.cast());
    match with(&material::DARK_MICA, wallpaper) {
        Ok(brush) => {
            tracing::info!("overlay background: Mica from the blurred wallpaper");
            brush.cast()
        }
        Err(error) => {
            tracing::warn!(%error, "no Mica for the overlay; it is opaque");
            opaque()
        }
    }
}

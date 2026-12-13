// Copyright (c) Modding Forge

//! Acrylic and Mica for the overlay, which Windows gives no backdrop because it
//! is never active. Built like WinUI builds them: the blurred backdrop takes
//! the luminosity of the luminosity color, then the hue and saturation of the
//! tint at the tint opacity. The luminosity color sets the brightness,
//! whatever is behind; most of its color remains.
//!
//! Composition takes effect graphs as `IGraphicsEffect` objects that describe
//! Direct2D effects; `Win2D` provides them in C#, here they are implemented
//! directly.

// `#[implement]` generates conversions marked `#[inline(always)]`.
#![allow(clippy::inline_always)]

use windows::{
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
    },
    UI::{
        Color,
        Composition::{
            CompositionBrush, CompositionEffectBrush, CompositionEffectSourceParameter, Compositor,
        },
    },
    Win32::{
        Foundation::{E_BOUNDS, E_INVALIDARG},
        Graphics::Direct2D::{
            CLSID_D2D1Blend, CLSID_D2D1Flood,
            Common::{D2D1_BLEND_MODE, D2D1_BLEND_MODE_COLOR, D2D1_BLEND_MODE_LUMINOSITY},
        },
        System::WinRT::Graphics::Direct2D::{
            GRAPHICS_EFFECT_PROPERTY_MAPPING, IGraphicsEffectD2D1Interop,
            IGraphicsEffectD2D1Interop_Impl,
        },
    },
    core::{GUID, HSTRING, Interface as _, PCWSTR, Result, h, implement},
};

/// Name of the wallpaper input of the effect graph.
const BACKDROP: &HSTRING = h!("Backdrop");

const fn gray(level: u8) -> Color {
    Color {
        A: 255,
        R: level,
        G: level,
        B: level,
    }
}

/// The Acrylic of the Windows volume flyout in dark mode, over what is behind
/// it. Fitted side by side with the flyout over a red window (220, 30, 30 ->
/// 133, 10, 10), black and white stripes (-> 48) and the desktop: the
/// luminosity is nearly fixed at about 46, most of the color behind remains.
pub const FLYOUT_ACRYLIC: Material = Material {
    luminosity: gray(46),
    luminosity_opacity: 0.98,
    tint: gray(46),
    tint_opacity: 0.22,
};

/// WinUI's dark Mica over the blurred wallpaper: tint #202020 at 0.8,
/// luminosity opacity 1.
pub const DARK_MICA: Material = Material {
    luminosity: gray(32),
    luminosity_opacity: 1.0,
    tint: gray(32),
    tint_opacity: 0.8,
};

/// A backdrop material.
#[derive(Clone, Copy, Debug)]
pub struct Material {
    /// Sets the brightness.
    pub luminosity: Color,
    pub luminosity_opacity: f32,
    /// Its hue and saturation replace the backdrop's at `tint_opacity`.
    pub tint: Color,
    pub tint_opacity: f32,
}

impl Material {
    /// A brush that draws the blurred `backdrop` in this material.
    pub fn brush(
        &self,
        compositor: &Compositor,
        backdrop: &CompositionBrush,
    ) -> Result<CompositionEffectBrush> {
        let backdrop_source: IGraphicsEffectSource =
            CompositionEffectSourceParameter::Create(BACKDROP)?.cast()?;
        // Composition applies Direct2D's COLOR and LUMINOSITY blend modes the
        // other way round; WinUI works around it the same way. Measured: with
        // the documented modes the result loses all color.
        //
        // Luminosity of the luminosity color, hue and saturation of the backdrop.
        let luminosity = blend(
            D2D1_BLEND_MODE_COLOR,
            backdrop_source,
            flood(self.luminosity, self.luminosity_opacity)?,
        )?;
        // Hue and saturation of the tint over that, at the tint opacity.
        let color = blend(
            D2D1_BLEND_MODE_LUMINOSITY,
            luminosity.cast()?,
            flood(self.tint, self.tint_opacity)?,
        )?;
        let brush = compositor.CreateEffectFactory(&color)?.CreateBrush()?;
        brush.SetSourceParameter(BACKDROP, backdrop)?;
        Ok(brush)
    }
}

/// A Direct2D effect described for Composition: its class, its properties in
/// index order and its inputs.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    class: GUID,
    properties: Vec<Property>,
    sources: Sources,
}

/// A Direct2D effect property value.
enum Property {
    /// A vector, e.g. a color.
    Floats(Vec<f32>),
    UInt(u32),
}

impl Property {
    fn to_value(&self) -> Result<IPropertyValue> {
        match self {
            Self::Floats(values) => PropertyValue::CreateSingleArray(values)?.cast(),
            Self::UInt(value) => PropertyValue::CreateUInt32(*value)?.cast(),
        }
    }
}

/// The inputs of an effect.
struct Sources(Vec<IGraphicsEffectSource>);

// SAFETY: an effect graph is built on the UI thread and read there once, by
// `Compositor::CreateEffectFactory`; it never crosses threads.
unsafe impl Send for Sources {}
// SAFETY: see above.
unsafe impl Sync for Sources {}

/// A flood (`ColorSourceEffect`) of `color` at `opacity`.
fn flood(color: Color, opacity: f32) -> Result<IGraphicsEffectSource> {
    let channel = |value: u8| f32::from(value) / 255.0;
    // D2D1_FLOOD_PROP_COLOR: straight-alpha RGBA.
    let rgba = [
        channel(color.R),
        channel(color.G),
        channel(color.B),
        opacity,
    ];
    let effect: IGraphicsEffect = Effect {
        class: CLSID_D2D1Flood,
        properties: vec![Property::Floats(rgba.to_vec())],
        sources: Sources(Vec::new()),
    }
    .into();
    effect.cast()
}

/// A blend of `foreground` over `background` in `mode`.
fn blend(
    mode: D2D1_BLEND_MODE,
    background: IGraphicsEffectSource,
    foreground: IGraphicsEffectSource,
) -> Result<IGraphicsEffect> {
    let mode = u32::try_from(mode.0).map_err(|_| E_INVALIDARG)?;
    Ok(Effect {
        class: CLSID_D2D1Blend,
        // D2D1_BLEND_PROP_MODE.
        properties: vec![Property::UInt(mode)],
        // Direct2D's blend takes the destination first, then the source.
        sources: Sources(vec![background, foreground]),
    }
    .into())
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }

    fn SetName(&self, _name: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.class)
    }

    fn GetNamedPropertyMapping(
        &self,
        _name: &PCWSTR,
        _index: *mut u32,
        _mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        // No property is animated by name.
        Err(E_INVALIDARG.into())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.properties.len() as u32)
    }

    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        self.properties
            .get(index as usize)
            .ok_or_else(|| windows::core::Error::from(E_BOUNDS))?
            .to_value()
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        self.sources
            .0
            .get(index as usize)
            .cloned()
            .ok_or_else(|| E_BOUNDS.into())
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.0.len() as u32)
    }
}

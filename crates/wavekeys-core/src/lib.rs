// Copyright (c) Modding Forge

//! Platform-independent settings and volume logic of WaveKeys.
//!
//! - [`config`]: persistent settings, including migration of 1.x files.
//! - [`target`]: which Wave Link mix, channel or output a key press changes.
//! - [`action`]: how a key press changes them.

pub mod action;
pub mod config;
pub mod target;

pub use action::{Action, Change, Feedback};
pub use config::{ChannelLevel, Config, ControlScope, MixKind, OutputTarget, OverlayConfig};
pub use target::{Focus, ForegroundApp, Icon, ResolveError, Resolved, Target};

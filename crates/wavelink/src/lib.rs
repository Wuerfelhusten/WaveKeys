// Copyright (c) Modding Forge

//! Client for the local Elgato Wave Link 3 JSON-RPC interface.
//!
//! Wave Link has no official public API. Method names and message shapes follow
//! the protocol notes of [WaveLink.Client](https://github.com/Agash/WaveLink.Client),
//! which were derived from the official Stream Deck plugin.
//!
//! - [`Client`] owns one WebSocket connection and correlates requests with responses.
//! - [`Snapshot`] mirrors Wave Link's mixes, channels and output devices and is
//!   kept current by applying [`Notification`]s.

mod client;
mod endpoint;
mod error;
mod model;
mod state;

pub use client::{Client, Notification, Notifications};
pub use endpoint::discover;
pub use error::{Error, Result};
pub use model::{App, Channel, ChannelMix, Image, MainOutput, Mix, Output, OutputDevice};
pub use state::{Applied, Snapshot};

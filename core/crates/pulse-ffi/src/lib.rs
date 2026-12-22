//! UniFFI boundary for Pulse. Keep platform capabilities outside the readers.
uniffi::setup_scaffolding!();
mod bridge;
mod data;
pub use bridge::*;

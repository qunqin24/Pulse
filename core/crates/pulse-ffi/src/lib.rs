//! UniFFI boundary for Pulse. Keep platform capabilities outside the readers.
uniffi::setup_scaffolding!();
mod bridge;
mod calc;
mod data;
mod ledger;
mod rules;
pub use bridge::*;

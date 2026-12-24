//! What the Windows window is told, and what it may ask for. Everything the
//! window shows is worked out here, so it can be tested without a window; the
//! C# side draws it and passes clicks back.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
mod activity;
mod backend;
mod card_parts;
mod credits;
mod dates;
mod demo;
mod demo_insight;
mod detail;
mod elsewhere;
mod extensions;
mod ffi;
mod history;
mod metrics;
mod money;
mod notices;
mod options;
mod owner;
#[cfg(test)]
mod pacing_tests;
mod placement;
mod ring_colour;
mod service;
mod shortcuts;
mod spend;
mod updates;
mod usage_now;
mod view;
mod words;

pub use service::{Command, Options, Service};

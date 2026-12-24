//! What the Windows window is told, and what it may ask for. Everything the
//! window shows is worked out here, so it can be tested without a window; the
//! C# side draws it and passes clicks back.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
mod activity;
mod backend;
mod dates;
mod demo;
mod elsewhere;
mod ffi;
mod history;
mod money;
mod notices;
mod options;
#[cfg(test)]
mod pacing_tests;
mod service;
mod spend;
mod updates;
mod view;
mod words;

pub use service::{Command, Options, Service};

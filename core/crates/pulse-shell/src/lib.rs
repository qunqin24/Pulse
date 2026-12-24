//! What the Windows window is told, and what it may ask for. Everything the
//! window shows is worked out here, so it can be tested without a window; the
//! C# side draws it and passes clicks back.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
mod backend;
mod demo;
mod ffi;
mod history;
mod notices;
mod options;
mod service;
mod updates;
mod view;
mod words;

pub use service::{Command, Options, Service};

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
mod demo_machine;
mod detail;
mod documentation;
mod elsewhere;
mod extensions;
mod ffi;
mod history;
mod links;
mod message;
mod metrics;
mod money;
mod notices;
mod options;
mod owner;
#[cfg(test)]
mod pacing_tests;
mod placement;
mod recap;
mod report;
mod ring_colour;
mod service;
mod shortcuts;
mod spend;
mod starter;
mod starter_tool;
mod status_line;
mod update_install;
mod updates;
mod usage_now;
mod usage_pages;
mod utilities;
mod view;
mod words;

pub use report::json_report;
pub use service::{Command, Options, Service};
pub use status_line::{leave_status_line, status_line};

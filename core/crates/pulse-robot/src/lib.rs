//! The robot that a ring can draw in place of the provider's icon
//! (Sources/Pulse/Panel/Robot on the Mac).
//!
//! The figures, their motion and their eyes are Open Bot Avatar's (MIT,
//! Copyright (c) 2026 Dominik Scholz; see THIRD_PARTY_NOTICES.md), run
//! unchanged in QuickJS. This crate decides what each robot shows (`rules`),
//! asks the script for frames on a thread of its own (`stage`) and hands them
//! on as path data that WPF can parse (`drawing`, `geometry`).
pub mod drawing;
pub mod fluffy;
pub mod geometry;
pub mod rules;
pub mod script;
pub mod stage;
mod wardrobe;

pub use rules::{Facts, Role, cast};
pub use stage::{OnView, Sink, Stage};

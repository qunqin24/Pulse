//! The live platform a standalone host runs on: network, saved keys, Pulse's
//! own files and command-line tools. Written for Windows, and compiled and
//! tested on the Mac wherever the behaviour is not Windows' own. The Mac app
//! does not use this crate; there Swift supplies these through `pulse-ffi`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
pub mod browser;
pub mod browser_keys;
pub mod download;
pub mod extensions;
pub mod folders;
pub mod http;
pub mod logins;
pub mod machine;
pub mod paths;
pub mod processes;
pub mod proxy;
pub mod secrets;
pub mod settings;
pub mod storage;
pub mod system;
#[cfg(windows)]
mod win_apps;
#[cfg(windows)]
mod win_bluetooth;
#[cfg(windows)]
mod win_browser;
#[cfg(windows)]
mod win_folder;
#[cfg(windows)]
mod win_gpu;
#[cfg(windows)]
mod win_job;
#[cfg(windows)]
mod win_machine;
#[cfg(windows)]
mod win_open;
#[cfg(windows)]
mod win_proxy;
#[cfg(windows)]
mod win_seal;
#[cfg(windows)]
mod win_servers;
#[cfg(windows)]
mod win_version;

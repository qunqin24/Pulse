//! Warp's synced account snapshot carries requests and cost, never tokens.
use crate::{Read, Reader, Records};
use pulse_platform::Env;
use std::path::PathBuf;

fn read(_env: &Env, _client: &str, _roots: &[PathBuf]) -> Read {
    Read::default()
}

pub const READER: Reader = Reader {
    clients: &["warp"],
    inputs: None,
    read: read as Records,
};

use crate::{Read, Reader};
use pulse_platform::Env;
use std::path::PathBuf;

pub const READER: Reader = Reader {
    clients: &["freebuff"],
    inputs: None,
    read: read,
};

/// The line a caller shows in place of a figure: no counters are persisted.
const LIMITATION: &str =
    "Freebuff stores no token counters; only character-based estimates exist, which Pulse does not report as usage.";

/// Always empty: the store has no reported counters to hand over.
fn read(_env: &Env, _client: &str, _roots: &[PathBuf]) -> Read {
    Read {
        records: Vec::new(),
        notes: vec![LIMITATION],
        reads_own_log: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // StructuredLogReadersTests.freebuff
    #[test]
    fn limitation_is_present() {
        assert!(!LIMITATION.is_empty());
    }
}

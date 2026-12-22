use crate::{Read, Reader};
use pulse_platform::Env;
use std::path::PathBuf;

pub const READER: Reader = Reader {
    clients: &["freebuff"],
    inputs: None,
    read,
};

/// The shell explains why the character estimate cannot be reported as tokens.
const LIMITATION: &str = "freebuff.noTokenCounters";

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

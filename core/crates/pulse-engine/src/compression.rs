//! Shared zstd transport for archived rollouts, DSH and Zed. The caller
//! decides whether records from a torn last frame are usable.
use std::io::{ErrorKind, Read};

pub const MAGIC: &[u8] = &[0x28, 0xb5, 0x2f, 0xfd];
pub const LIMIT: usize = 64 * 1024 * 1024;
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    TooLarge,
    Corrupt,
}
pub struct Decoded {
    pub bytes: Vec<u8>,
    pub complete: bool,
}
pub fn decode(data: &[u8], raw_limit: usize, decoded_limit: usize) -> Result<Decoded, Failure> {
    if data.len() > raw_limit {
        return Err(Failure::TooLarge);
    }
    let decoder = zstd::stream::read::Decoder::with_buffer(data).map_err(|_| Failure::Corrupt)?;
    let mut bytes = Vec::new();
    let result = decoder
        .take((decoded_limit as u64).saturating_add(1))
        .read_to_end(&mut bytes);
    if bytes.len() > decoded_limit {
        return Err(Failure::TooLarge);
    }
    let complete = match result {
        Ok(_) => true,
        Err(e) if e.kind() == ErrorKind::UnexpectedEof => false,
        Err(_) => return Err(Failure::Corrupt),
    };
    Ok(Decoded { bytes, complete })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_boundaries() -> Result<(), std::io::Error> {
        let frame = zstd::stream::encode_all(&b"first\n"[..], 1)?;
        let mut data = frame.clone();
        data.extend_from_slice(&frame);
        assert!(decode(&data, LIMIT, 12).is_ok_and(|d| d.complete && d.bytes == b"first\nfirst\n"));
        assert!(matches!(decode(&data, LIMIT, 11), Err(Failure::TooLarge)));
        data.pop();
        assert!(
            decode(&data, LIMIT, LIMIT)
                .is_ok_and(|d| !d.complete && d.bytes.starts_with(b"first\n"))
        );
        assert!(matches!(
            decode(b"unknown", LIMIT, LIMIT),
            Err(Failure::Corrupt)
        ));
        Ok(())
    }
}

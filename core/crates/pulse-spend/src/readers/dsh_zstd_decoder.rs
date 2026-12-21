//! Bundled-zstd decoder facade for DeepSeek Harness transcripts.
//!
//! The transport itself lives in `pulse_engine::compression`; this module keeps
//! the Swift reader's ceilings, magic check and failure vocabulary.
use pulse_engine::compression;

pub const MAGIC: &[u8] = compression::MAGIC;
pub const MAX_RAW_BYTES: usize = compression::LIMIT;
pub const MAX_DECODED_BYTES: usize = compression::LIMIT;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Corrupt(String),
    TooLarge,
}

impl Failure {
    pub fn description(&self) -> String {
        match self {
            Self::Corrupt(reason) => format!("zstd decode failed: {reason}"),
            Self::TooLarge => "zstd stream exceeded the decoding ceiling".into(),
        }
    }
}

pub fn is_zstd(data: &[u8]) -> bool {
    data.len() >= MAGIC.len() && data.starts_with(MAGIC)
}

pub fn decode(data: &[u8]) -> Result<Vec<u8>, Failure> {
    decode_with_limits(data, MAX_RAW_BYTES, MAX_DECODED_BYTES)
}

/// A torn trailing frame's decodable prefix is returned, matching
/// `DSHZstdDecoder.decode`. Callers that need a whole frame check
/// `complete` themselves.
pub fn decode_with_limits(
    data: &[u8],
    raw_limit: usize,
    decoded_limit: usize,
) -> Result<Vec<u8>, Failure> {
    match compression::decode(data, raw_limit, decoded_limit) {
        Ok(decoded) => Ok(decoded.bytes),
        Err(compression::Failure::TooLarge) => Err(Failure::TooLarge),
        Err(compression::Failure::Corrupt) => {
            Err(Failure::Corrupt("data corruption detected".into()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw_frame(payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD];
        let count = payload.len();
        if count < 256 {
            frame.push(0x20);
            frame.push(count as u8);
        } else {
            frame.push(0x60);
            frame.push((count & 0xFF) as u8);
            frame.push(((count >> 8) & 0xFF) as u8);
        }
        let header: u32 = 1 | ((count as u32) << 3);
        frame.push((header & 0xFF) as u8);
        frame.push(((header >> 8) & 0xFF) as u8);
        frame.push(((header >> 16) & 0xFF) as u8);
        frame.extend_from_slice(payload);
        frame
    }

    // StructuredLogReadersTests.dshCorruptZstd
    #[test]
    fn corrupt_frame() {
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0x24, 5];
        let header: u32 = 1 | (5 << 3);
        frame.extend_from_slice(&[
            (header & 0xFF) as u8,
            ((header >> 8) & 0xFF) as u8,
            ((header >> 16) & 0xFF) as u8,
        ]);
        frame.extend_from_slice(b"hello");
        frame.extend_from_slice(&[0, 0, 0, 0]);
        assert!(matches!(decode(&frame), Err(Failure::Corrupt(_))));
    }

    // StructuredLogReadersTests.dshTornTrailingFrame
    #[test]
    fn torn_trailing_frame_keeps_prefix() {
        let first = raw_frame(b"{\"a\":1}\n");
        let second = raw_frame(b"{\"b\":2}\n");
        let mut stream = first.clone();
        stream.extend_from_slice(&second[..6]);
        let decoded = decode(&stream).unwrap_or_default();
        assert_eq!(decoded, b"{\"a\":1}\n");
        let lines: Vec<_> = decoded
            .split(|&b| b == b'\n')
            .filter(|line| !line.is_empty())
            .collect();
        assert_eq!(lines, [&b"{\"a\":1}"[..]]);
    }

    // BundledZstdTests.cliFrames / cliFramesStreamed: two frames and torn tail
    #[test]
    fn concatenated_frames() {
        let first = raw_frame(b"first\n");
        let second = raw_frame(b"second\n");
        let first = raw_frame(b"first\n");
        let second = raw_frame(b"second\n");
        let mut data = first.clone();
        data.extend_from_slice(&second);
        assert_eq!(decode(&data).unwrap_or_default(), b"first\nsecond\n");
        // Cut inside the second frame's payload: its decodable prefix survives.
        data.truncate(data.len() - 2);
        assert_eq!(decode(&data).unwrap_or_default(), b"first\nsecon");
        // Cut in the second frame's header: only the complete first frame is kept.
        let mut header_cut = first.clone();
        header_cut.extend_from_slice(&second[..6]);
        assert_eq!(decode(&header_cut).unwrap_or_default(), b"first\n");
        assert_eq!(
            decode_with_limits(&first, 0, MAX_DECODED_BYTES),
            Err(Failure::TooLarge)
        );
    }
}

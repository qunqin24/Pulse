//! A read-only LevelDB, enough of one to answer what a page of one origin kept
//! in a Chromium browser's `localStorage`. The rules are the Mac's
//! (`ChromiumLocalStorage.swift`), which explains the format and each refusal.
//! Every length here comes from another program's file: each is checked against
//! the bytes that remain, and what does not add up is dropped, never half-read.
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

struct Entry {
    key: Vec<u8>,
    /// None for a deletion, which must beat the write it cancels.
    value: Option<Vec<u8>>,
    sequence: u64,
}

/// What `origin` kept in the store in this folder. An error only when a file
/// that belongs to the store could not be opened.
pub(super) fn values(folder: &Path, origin: &str) -> io::Result<BTreeMap<String, String>> {
    let mut prefix = format!("_{origin}").into_bytes();
    prefix.push(0);
    let mut newest: BTreeMap<String, (u64, Option<String>)> = BTreeMap::new();
    for file in std::fs::read_dir(folder)?.flatten() {
        let path = file.path();
        let opened = || match File::open(&path) {
            // Compacted away between the listing and now.
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            other => other.map(Some),
        };
        let entries = match path.extension().and_then(|end| end.to_str()) {
            Some("log") => {
                let Some(mut file) = opened()? else { continue };
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes)?;
                log(&bytes, &prefix)
            }
            Some("ldb" | "sst") => {
                let Some(mut file) = opened()? else { continue };
                table(&mut file, &prefix).unwrap_or_default()
            }
            _ => continue,
        };
        for entry in entries {
            let Some(name) = entry.key.strip_prefix(prefix.as_slice()).and_then(text) else {
                continue;
            };
            if newest
                .get(&name)
                .is_none_or(|(sequence, _)| *sequence <= entry.sequence)
            {
                let value = entry.value.as_deref().and_then(text);
                newest.insert(name, (entry.sequence, value));
            }
        }
    }
    Ok(newest
        .into_iter()
        .filter_map(|(name, (_, value))| Some((name, value?)))
        .collect())
}

/// One byte saying the encoding, then the text: 1 for one byte a character, 0
/// for UTF-16.
fn text(bytes: &[u8]) -> Option<String> {
    match bytes.split_first()? {
        (1, body) => Some(String::from_utf8_lossy(body).into_owned()),
        (0, body) if body.len() % 2 == 0 => {
            let units: Vec<u16> = body
                .chunks_exact(2)
                .map(|pair| pair.iter().rev().fold(0, |sum, b| sum << 8 | u16::from(*b)))
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
        _ => None,
    }
}

const BLOCK: usize = 32_768;
const HEADER: usize = 7;

/// What the store has not sorted yet: records framed into fixed blocks, a long
/// one split over several.
fn log(bytes: &[u8], prefix: &[u8]) -> Vec<Entry> {
    let mut entries = Vec::new();
    // None is "nothing begun"; empty is "a first part without bytes".
    let mut pending: Option<Vec<u8>> = None;
    let mut offset = 0;
    while let Some(rest) = bytes.get(offset..) {
        let room = BLOCK - offset % BLOCK;
        if room < HEADER {
            offset += room;
            continue;
        }
        let Some((&[_, _, _, _, low, high, kind], rest)) = rest.split_first_chunk::<HEADER>()
        else {
            break;
        };
        // The rest of the block was left empty; the log goes on after it.
        if kind == 0 {
            offset += room;
            continue;
        }
        let length = usize::from(u16::from_le_bytes([low, high]));
        // A record never crosses a block.
        let Some(payload) = rest.get(..length).filter(|_| length <= room - HEADER) else {
            break;
        };
        offset += HEADER + length;
        match kind {
            1 => {
                pending = None;
                entries.extend(batch(payload, prefix).unwrap_or_default());
            }
            2 => pending = Some(payload.to_vec()),
            3 | 4 => {
                if let Some(chain) = &mut pending {
                    chain.extend_from_slice(payload);
                }
                if kind == 4 {
                    if let Some(chain) = pending.take() {
                        entries.extend(batch(&chain, prefix).unwrap_or_default());
                    }
                }
            }
            _ => break,
        }
    }
    entries
}

/// A sequence, a count and that many writes, all of them or none.
fn batch(bytes: &[u8], prefix: &[u8]) -> Option<Vec<Entry>> {
    let (sequence, rest) = bytes.split_first_chunk::<8>()?;
    let (count, mut rest) = rest.split_first_chunk::<4>()?;
    let sequence = u64::from_le_bytes(*sequence);
    let mut entries = Vec::new();
    for index in 0..u32::from_le_bytes(*count) {
        let (kind, after) = rest.split_first()?;
        rest = after;
        let key = sized(&mut rest)?;
        let value = match kind {
            1 => Some(sized(&mut rest)?),
            0 => None,
            _ => return None,
        };
        if key.starts_with(prefix) {
            entries.push(Entry {
                key: key.to_vec(),
                value: value.map(<[u8]>::to_vec),
                sequence: sequence.wrapping_add(index.into()),
            });
        }
    }
    rest.is_empty().then_some(entries)
}

/// As many bytes as the number before them says.
fn sized<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let length = usize::try_from(varint(rest)?).ok()?;
    let (taken, after) = rest.split_at_checked(length)?;
    *rest = after;
    Some(taken)
}

const FOOTER: usize = 48;
const MAGIC: [u8; 8] = [0x57, 0xfb, 0x80, 0x8b, 0x24, 0x75, 0x47, 0xdb];

/// A sorted file, read through its index, so that only the blocks which can
/// hold the prefix are opened at all.
fn table(file: &mut (impl Read + Seek), prefix: &[u8]) -> Option<Vec<Entry>> {
    let size = file.seek(SeekFrom::End(0)).ok()?;
    let footer = slice(file, size, size.checked_sub(FOOTER as u64)?, FOOTER as u64)?;
    let mut handles = footer.strip_suffix(&MAGIC)?;
    // The first handle is the filter's, of no use here.
    varint(&mut handles)?;
    varint(&mut handles)?;
    let index = block(file, size, &mut handles)?;

    let end = after(prefix);
    let mut entries = Vec::new();
    let mut previous: Option<Vec<u8>> = None;
    // An index entry's key is at or above every key in its block, and below
    // every key in the next.
    for (key, handle) in items(&index)? {
        let separator = key.get(..key.len().saturating_sub(8))?.to_vec();
        if let (Some(end), Some(previous)) = (&end, &previous) {
            if previous >= end {
                break;
            }
        }
        let below = separator.as_slice() < prefix;
        previous = Some(separator);
        if below {
            continue;
        }
        let Some(data) = block(file, size, &mut handle.as_slice()) else {
            continue;
        };
        entries.extend(
            items(&data)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|(key, value)| entry(key, value))
                .filter(|entry| entry.key.starts_with(prefix)),
        );
    }
    Some(entries)
}

/// The key's last eight bytes are its sequence and whether it is a deletion.
fn entry(mut key: Vec<u8>, value: Vec<u8>) -> Option<Entry> {
    let trailer = u64::from_le_bytes(*key.last_chunk::<8>()?);
    key.truncate(key.len() - 8);
    let value = match trailer & 0xff {
        0 => None,
        1 => Some(value),
        _ => return None,
    };
    Some(Entry {
        key,
        value,
        sequence: trailer >> 8,
    })
}

fn slice(file: &mut (impl Read + Seek), size: u64, offset: u64, length: u64) -> Option<Vec<u8>> {
    if length > size.checked_sub(offset)? {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0; usize::try_from(length).ok()?];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

/// The block a handle points at: its contents, one byte for how they are
/// packed, and a checksum.
fn block(file: &mut (impl Read + Seek), size: u64, handle: &mut &[u8]) -> Option<Vec<u8>> {
    let offset = varint(handle)?;
    let length = varint(handle)?;
    let whole = slice(file, size, offset, length.checked_add(5)?)?;
    let (contents, trailer) = whole.split_at_checked(whole.len() - 5)?;
    match trailer.first()? {
        0 => Some(contents.to_vec()),
        1 => unpack(contents),
        _ => None,
    }
}

type Item = (Vec<u8>, Vec<u8>);

/// The entries of a block. Each key is written as what differs from the one
/// before it.
fn items(block: &[u8]) -> Option<Vec<Item>> {
    let (rest, restarts) = block.split_last_chunk::<4>()?;
    let restarts = usize::try_from(u32::from_le_bytes(*restarts)).ok()?;
    // Entries stop where the restart array begins, and may not borrow from it.
    let mut rest = rest.get(..rest.len().checked_sub(restarts.checked_mul(4)?)?)?;
    let mut items: Vec<Item> = Vec::new();
    while !rest.is_empty() {
        let shared = usize::try_from(varint(&mut rest)?).ok()?;
        let unshared = usize::try_from(varint(&mut rest)?).ok()?;
        let length = usize::try_from(varint(&mut rest)?).ok()?;
        let mut key = match items.last() {
            Some((previous, _)) => previous.get(..shared)?.to_vec(),
            None if shared == 0 => Vec::new(),
            None => return None,
        };
        let (new, after) = rest.split_at_checked(unshared)?;
        let (value, after) = after.split_at_checked(length)?;
        rest = after;
        key.extend_from_slice(new);
        items.push((key, value.to_vec()));
    }
    Some(items)
}

/// The first key that cannot start with this. None when there is none.
fn after(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut bound = prefix.to_vec();
    while let Some(last) = bound.pop() {
        if last != 0xff {
            bound.push(last + 1);
            return Some(bound);
        }
    }
    None
}

/// Seven bits a byte, the lowest first, the high bit set while more follow. The
/// tenth byte has room for one bit; more would be a wrong, smaller number.
fn varint(rest: &mut &[u8]) -> Option<u64> {
    let mut result = 0;
    for shift in (0..64).step_by(7) {
        let (byte, after) = rest.split_first()?;
        *rest = after;
        if shift == 63 && byte & 0x7f > 1 {
            return None;
        }
        result |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(result);
        }
    }
    None
}

/// Far past any block LevelDB writes, so a broken length cannot ask for all
/// the memory there is.
const LARGEST: u64 = 256 << 20;

/// Raw Snappy: the length, then runs to copy out and references back into what
/// is already written.
fn unpack(mut rest: &[u8]) -> Option<Vec<u8>> {
    let total = varint(&mut rest).filter(|total| *total <= LARGEST)?;
    let total = usize::try_from(total).ok()?;
    let mut out = Vec::with_capacity(total);
    while let Some((&tag, after)) = rest.split_first() {
        rest = after;
        let high = usize::from(tag >> 2);
        let (length, distance) = match tag & 3 {
            0 => {
                let length = match high {
                    60.. => little(&mut rest, high - 59)?,
                    _ => high,
                };
                let (run, after) = rest.split_at_checked(length.checked_add(1)?)?;
                rest = after;
                if run.len() > total - out.len() {
                    return None;
                }
                out.extend_from_slice(run);
                continue;
            }
            1 => (
                4 + (high & 7),
                usize::from(tag >> 5) << 8 | little(&mut rest, 1)?,
            ),
            2 => (high + 1, little(&mut rest, 2)?),
            _ => (high + 1, little(&mut rest, 4)?),
        };
        if distance == 0 || length > total - out.len() {
            return None;
        }
        let from = out.len().checked_sub(distance)?;
        if distance >= length {
            out.extend_from_within(from..from + length);
        } else {
            // A shorter distance repeats what this same copy is writing.
            for index in from..from + length {
                out.push(*out.get(index)?);
            }
        }
    }
    (out.len() == total).then_some(out)
}

fn little(rest: &mut &[u8], count: usize) -> Option<usize> {
    let (bytes, after) = rest.split_at_checked(count)?;
    *rest = after;
    Some(
        bytes
            .iter()
            .rev()
            .fold(0, |sum, byte| sum << 8 | usize::from(*byte)),
    )
}

#[cfg(test)]
#[path = "level_db_tests.rs"]
pub(super) mod tests;

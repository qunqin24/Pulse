//! Tells when something under a folder is written, so that nothing has to be
//! looked for while nothing happens.
use std::path::{Path, PathBuf};

/// What was written, or None when Windows lost count or the folder is gone, so
/// that only looking through it can say.
pub type Tell = Box<dyn Fn(Option<Vec<PathBuf>>) + Send>;

/// Goes on until it is dropped.
pub struct Watch {
    #[cfg(windows)]
    folder: crate::win_folder::Folder,
}

impl Watch {
    /// Nothing more will be told, because the folder is gone.
    pub fn is_over(&self) -> bool {
        #[cfg(windows)]
        return self.folder.is_over();
        #[cfg(not(windows))]
        true
    }
}

/// None where a folder cannot be watched, which is everywhere but on Windows.
#[cfg(windows)]
pub fn watch(folder: &Path, tell: Tell) -> Option<Watch> {
    let folder = crate::win_folder::Folder::open(folder, tell).ok()?;
    Some(Watch { folder })
}

#[cfg(not(windows))]
pub fn watch(_: &Path, _: Tell) -> Option<Watch> {
    None
}

/// The names in a buffer of `FILE_NOTIFY_INFORMATION`: how far on the next one
/// is, what happened, the length of the name in bytes, then the name.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn names(buffer: &[u8]) -> Vec<String> {
    let number = |at: usize| -> Option<usize> {
        let bytes = buffer.get(at..at.checked_add(4)?)?.try_into().ok()?;
        usize::try_from(u32::from_le_bytes(bytes)).ok()
    };
    let mut found = Vec::new();
    let mut at = 0;
    loop {
        let (Some(next), Some(length)) = (number(at), number(at + 8)) else {
            return found;
        };
        let Some(name) = buffer.get(at + 12..(at + 12).saturating_add(length)) else {
            return found;
        };
        let units: Vec<u16> = name
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        found.push(String::from_utf16_lossy(&units));
        if next == 0 {
            return found;
        }
        at = at.saturating_add(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, last: bool) -> Vec<u8> {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        // Each begins at a multiple of four.
        let size = (12 + name.len()).next_multiple_of(4);
        let next = if last { 0 } else { size as u32 };
        let mut bytes = Vec::new();
        bytes.extend(next.to_le_bytes());
        bytes.extend(3_u32.to_le_bytes());
        bytes.extend((name.len() as u32).to_le_bytes());
        bytes.extend(name);
        bytes.resize(size, 0);
        bytes
    }

    #[test]
    fn every_name_is_read_and_a_broken_buffer_ends_it() {
        let whole = [entry(r"p\one.jsonl", false), entry("项目", true)].concat();
        assert_eq!(names(&whole), [r"p\one.jsonl", "项目"]);
        assert_eq!(names(&whole[..whole.len() - 4]), [r"p\one.jsonl"]);
        assert!(names(&[]).is_empty());
        assert!(names(&[0xff; 16]).is_empty());
    }
}

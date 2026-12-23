//! `Storage` over Pulse's data folder.
use chrono::{DateTime, Utc};
use pulse_model::Instant;
use pulse_platform::Storage;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

/// Waits between attempts, a little over half a second in all.
const WAITS_MS: [u64; 6] = [10, 20, 40, 80, 160, 320];

/// Access denied, sharing violation and lock violation: what Windows answers
/// while an antivirus or another reader holds the file open.
fn is_contention(windows: bool, code: Option<i32>) -> bool {
    windows && matches!(code, Some(5 | 32 | 33))
}

fn retrying<T>(windows: bool, mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for wait in WAITS_MS {
        match operation() {
            Err(error) if is_contention(windows, error.raw_os_error()) => {
                std::thread::sleep(Duration::from_millis(wait));
            }
            result => return result,
        }
    }
    operation()
}

/// The whole file, waiting out another program that holds it for a moment.
pub(crate) fn read(file: &Path) -> io::Result<Vec<u8>> {
    retrying(cfg!(windows), || std::fs::read(file))
}

/// Replace a file whole: a crash leaves the old contents or the new, never half.
/// The one way this crate writes Pulse's own files.
pub fn write_atomic(file: &Path, bytes: &[u8]) -> bool {
    let Some(folder) = file.parent() else {
        return false;
    };
    let write = || -> io::Result<()> {
        std::fs::create_dir_all(folder)?;
        let mut next = tempfile::NamedTempFile::new_in(folder)?;
        next.write_all(bytes)?;
        next.as_file().sync_all()?;
        let mut next = Some(next);
        retrying(cfg!(windows), || {
            let Some(temporary) = next.take() else {
                return Err(io::ErrorKind::NotFound.into());
            };
            temporary.persist(file).map(drop).map_err(|failed| {
                next = Some(failed.file);
                failed.error
            })
        })
    };
    write().is_ok()
}

/// One path component that means the same file on Windows and on the Mac.
fn safe_component(part: &str) -> bool {
    // Windows drops trailing dots and spaces, so "..." or "a." would name
    // another file. This also refuses "." and "..".
    if part.is_empty() || part.ends_with(['.', ' ']) {
        return false;
    }
    // A colon is a drive prefix or an alternate data stream.
    if part
        .chars()
        .any(|c| c.is_control() || r#"<>:"\|?*"#.contains(c))
    {
        return false;
    }
    // Device names are reserved with any extension.
    let stem = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return false;
    }
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !port.is_some_and(|number| {
        let mut digits = number.chars();
        matches!(digits.next(), Some('0'..='9' | '¹' | '²' | '³')) && digits.next().is_none()
    })
}

/// A relative name, with `/` between folders, that cannot leave its folder.
fn safe_name(name: &str) -> bool {
    name.split('/').all(safe_component)
}

pub struct NativeStorage {
    folder: PathBuf,
}

impl NativeStorage {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    fn file(&self, name: &str) -> Option<PathBuf> {
        safe_name(name).then(|| self.folder.join(name))
    }
}

impl Storage for NativeStorage {
    fn load(&self, name: &str) -> Option<Vec<u8>> {
        read(&self.file(name)?).ok()
    }

    fn save(&self, name: &str, bytes: Option<Vec<u8>>) -> bool {
        let Some(file) = self.file(name) else {
            return false;
        };
        match bytes {
            Some(bytes) => write_atomic(&file, &bytes),
            None => match retrying(cfg!(windows), || std::fs::remove_file(&file)) {
                Ok(()) => true,
                Err(error) => error.kind() == io::ErrorKind::NotFound,
            },
        }
    }

    fn metadata(&self, name: &str) -> Option<(u64, Instant)> {
        let meta = std::fs::metadata(self.file(name)?).ok()?;
        if !meta.is_file() {
            return None;
        }
        let modified: DateTime<Utc> = meta.modified().ok()?.into();
        Some((meta.len(), modified))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_core_uses_are_accepted() {
        for name in [
            "last-readings.json",
            "ledger-7-codex.bin.delta",
            "settings.customModelPrices",
            "claudeCode.primaryAccountFingerprint",
            "history/codex#3F2A.json",
            "console.json",
            "com10",
        ] {
            assert!(safe_name(name), "{name}");
        }
    }

    #[test]
    fn names_that_could_leave_the_folder_or_mean_a_device_are_refused() {
        for name in [
            "",
            "/etc/x",
            "\\\\server\\share",
            "..",
            "../x",
            "a/../x",
            "a//b",
            "a/",
            "./a",
            "a\\..\\x",
            "C:x",
            "C:\\x",
            "name:stream",
            "CON",
            "nul",
            "Nul.json",
            "aux .txt",
            "COM1",
            "com¹",
            "a/LPT9.log",
            "CONOUT$",
            "a.",
            "a ",
            "...",
            "a?b",
            "a\0b",
        ] {
            assert!(!safe_name(name), "{name}");
        }
    }

    #[test]
    fn saves_loads_replaces_and_removes() {
        let folder = tempfile::tempdir().unwrap();
        let storage = NativeStorage::new(folder.path().join("Pulse"));
        assert_eq!(storage.load("a.json"), None);
        assert_eq!(storage.metadata("a.json"), None);
        assert!(storage.save("a.json", None));
        assert!(storage.save("a.json", Some(b"one".to_vec())));
        assert!(storage.save("a.json", Some(b"three".to_vec())));
        assert_eq!(storage.load("a.json"), Some(b"three".to_vec()));
        assert_eq!(storage.metadata("a.json").map(|m| m.0), Some(5));
        assert!(storage.save("nested/b", Some(vec![1])));
        assert_eq!(storage.metadata("nested"), None);
        assert!(storage.save("a.json", None));
        assert_eq!(storage.load("a.json"), None);
        // No temporary file is left behind.
        assert_eq!(
            std::fs::read_dir(folder.path().join("Pulse"))
                .unwrap()
                .count(),
            1
        );
    }

    #[test]
    fn refused_names_touch_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let outside = folder.path().join("outside");
        std::fs::write(&outside, b"kept").unwrap();
        let storage = NativeStorage::new(folder.path().join("Pulse"));
        assert!(!storage.save("../outside", Some(b"new".to_vec())));
        assert!(!storage.save("../outside", None));
        assert_eq!(storage.load("../outside"), None);
        assert_eq!(storage.metadata("../outside"), None);
        assert_eq!(std::fs::read(&outside).unwrap(), b"kept");
    }

    #[test]
    fn only_windows_contention_is_retried_and_only_so_often() {
        let run = |windows, code, failures: usize| {
            let mut calls = 0;
            let result = retrying(windows, || {
                calls += 1;
                if calls > failures {
                    Ok(())
                } else {
                    Err(io::Error::from_raw_os_error(code))
                }
            });
            (result.is_ok(), calls)
        };
        assert_eq!(run(true, 32, 2), (true, 3));
        assert_eq!(run(true, 32, 100), (false, WAITS_MS.len() + 1));
        assert_eq!(run(true, 2, 100), (false, 1));
        assert_eq!(run(false, 32, 100), (false, 1));
    }
}

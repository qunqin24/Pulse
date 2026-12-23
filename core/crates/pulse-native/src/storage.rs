//! `Storage` over Pulse's data folder.
use std::{io::Write, path::Path};

/// Replace a file whole: a crash leaves the old contents or the new, never half.
/// The one way this crate writes Pulse's own files.
pub fn write_atomic(file: &Path, bytes: &[u8]) -> bool {
    let Some(folder) = file.parent() else {
        return false;
    };
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(folder)?;
        let mut next = tempfile::NamedTempFile::new_in(folder)?;
        next.write_all(bytes)?;
        next.as_file().sync_all()?;
        next.persist(file)?;
        Ok(())
    };
    write().is_ok()
}

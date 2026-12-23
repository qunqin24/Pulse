//! Read-only platform services. Neither parity nor the test environment installs these.
use super::*;
use std::fs;
use std::io::{Read, Seek, SeekFrom};

pub struct SystemClock;

#[async_trait]
impl Clock for SystemClock {
    fn now(&self) -> Instant {
        chrono::Utc::now()
    }
    fn zone(&self) -> chrono_tz::Tz {
        iana_time_zone::get_timezone()
            .ok()
            .and_then(|name| name.parse().ok())
            .unwrap_or(chrono_tz::UTC)
    }
    async fn sleep(&self, delay: Duration) {
        tokio::time::sleep(delay).await;
    }
}

pub struct SystemFiles;

impl Files for SystemFiles {
    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        self.is_file(path).then(|| fs::read(path).ok()).flatten()
    }
    fn length(&self, path: &Path) -> Option<u64> {
        let meta = fs::metadata(path).ok()?;
        meta.is_file().then_some(meta.len())
    }
    #[cfg(unix)]
    fn identity(&self, path: &Path) -> Option<u64> {
        use std::os::unix::fs::MetadataExt;
        Some(fs::metadata(path).ok()?.ino())
    }
    fn read_range(&self, path: &Path, offset: u64, limit: usize) -> Option<Vec<u8>> {
        if offset > self.length(path)? {
            return None;
        }
        let mut file = fs::File::open(path).ok()?;
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut out = Vec::new();
        file.take(limit as u64).read_to_end(&mut out).ok()?;
        Some(out)
    }
    fn list(&self, path: &Path) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(path) else {
            return Vec::new();
        };
        let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        paths
    }
    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }
    fn is_link(&self, path: &Path) -> bool {
        path.is_symlink()
    }
    fn on_disk(&self, path: &Path) -> Option<PathBuf> {
        Some(path.to_owned())
    }
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
    fn modified(&self, path: &Path) -> Option<Instant> {
        Some(fs::metadata(path).ok()?.modified().ok()?.into())
    }
    fn canonical(&self, path: &Path) -> PathBuf {
        path.canonicalize()
            .map_or_else(|_| path.into(), without_verbatim)
    }
}

/// Windows resolves a path to its `\\?\C:\` spelling, which few tools accept.
/// A path too long for the ordinary spelling keeps it.
fn without_verbatim(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') && rest.len() < 260 => rest.into(),
        _ => path,
    }
}

#[cfg(test)]
#[test]
fn resolved_paths_keep_the_ordinary_spelling() {
    let plain = |text: &str| without_verbatim(text.into());
    assert_eq!(plain(r"\\?\C:\a"), Path::new(r"C:\a"));
    assert_eq!(plain(r"\\?\UNC\h\s"), Path::new(r"\\?\UNC\h\s"));
    assert_eq!(plain("/a/b"), Path::new("/a/b"));
}

pub struct SystemPaths {
    home: PathBuf,
    data: PathBuf,
}
impl SystemPaths {
    pub fn current() -> Option<Self> {
        let home = PathBuf::from(std::env::var_os(if cfg!(windows) {
            "USERPROFILE"
        } else {
            "HOME"
        })?);
        if !home.is_absolute() {
            return None;
        }
        let data = if cfg!(windows) {
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Pulse")
        } else {
            home.join("Library/Application Support/Pulse")
        };
        Some(Self { home, data })
    }
}
impl Paths for SystemPaths {
    fn home(&self) -> &Path {
        &self.home
    }
    fn pulse_data(&self) -> &Path {
        &self.data
    }
    fn config(&self, _tool: &str) -> Option<&Path> {
        None
    }
}

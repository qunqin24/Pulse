//! The system Pulse runs on, for the few requests that must name it.

/// Its name and version, or None when it cannot be told.
pub fn version() -> Option<(&'static str, String)> {
    #[cfg(windows)]
    return Some(("Windows", crate::win_version::current()?));
    #[cfg(not(windows))]
    None
}

//! What Windows has to say before a browser's own files can be read: which
//! browser opens links, and what opens the cookies that a Chromium browser
//! sealed for this Windows user (`os_crypt` in Chromium's source).

/// The three questions, apart from the files, so that the files' formats can be
/// tested where there is no Windows.
pub trait BrowserKeys: Send + Sync {
    /// Opens what the data protection API sealed for the signed-in user.
    fn unprotect(&self, sealed: &[u8]) -> Option<Vec<u8>>;
    /// AES-256-GCM, with the 16-byte tag at the end of `sealed`. None when the
    /// tag does not match.
    fn open(&self, key: &[u8], nonce: &[u8], sealed: &[u8]) -> Option<Vec<u8>>;
    /// The ProgID of what opens `https` addresses.
    fn opens_links(&self) -> Option<String>;
}

/// This computer's own answers. Everything is None away from Windows.
pub struct SystemKeys;

#[cfg(windows)]
impl BrowserKeys for SystemKeys {
    fn unprotect(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        crate::win_seal::unprotect(sealed)
    }
    fn open(&self, key: &[u8], nonce: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        crate::win_browser::open(key, nonce, sealed)
    }
    fn opens_links(&self) -> Option<String> {
        crate::win_browser::opens_links()
    }
}

#[cfg(not(windows))]
impl BrowserKeys for SystemKeys {
    fn unprotect(&self, _: &[u8]) -> Option<Vec<u8>> {
        None
    }
    fn open(&self, _: &[u8], _: &[u8], _: &[u8]) -> Option<Vec<u8>> {
        None
    }
    fn opens_links(&self) -> Option<String> {
        None
    }
}

/// Another program has the file open and shares it with nobody
/// (`ERROR_SHARING_VIOLATION`, `ERROR_LOCK_VIOLATION`).
pub fn is_locked(error: &std::io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33))
}

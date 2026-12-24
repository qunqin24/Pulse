//! Sealing with Windows' data protection API, for the current user only.
#![allow(unsafe_code)]

use crate::secrets::Sealer;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

/// `CRYPTPROTECT_LOCAL_MACHINE` is never set, so only this Windows user can
/// open what is sealed. The purpose is passed as the optional entropy.
pub(crate) struct Dpapi;

/// A view of `bytes` for a call that only reads it.
fn blob(bytes: &[u8]) -> Option<CRYPT_INTEGER_BLOB> {
    Some(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).ok()?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// Copies an output blob and frees it, zeroing it first when it is plain text.
///
/// # Safety
/// `out` must be the untouched result of a successful protect or unprotect call.
unsafe fn take(out: CRYPT_INTEGER_BLOB, plain: bool) -> Option<Vec<u8>> {
    if out.pbData.is_null() {
        return None;
    }
    // SAFETY: the call succeeded, so `pbData` points to `cbData` bytes that
    // nothing else holds until they are freed below.
    let bytes = unsafe { std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize) };
    let copy = bytes.to_vec();
    if plain {
        bytes.fill(0);
        std::hint::black_box(bytes);
    }
    // SAFETY: Windows allocated this buffer with LocalAlloc, it is freed once,
    // and the slice over it is not used again.
    unsafe { LocalFree(out.pbData.cast()) };
    Some(copy)
}

const EMPTY: CRYPT_INTEGER_BLOB = CRYPT_INTEGER_BLOB {
    cbData: 0,
    pbData: null_mut(),
};

impl Sealer for Dpapi {
    fn seal(&self, plain: &[u8], purpose: &str) -> Option<Vec<u8>> {
        let input = blob(plain)?;
        let entropy = blob(purpose.as_bytes())?;
        let mut out = EMPTY;
        // SAFETY: both input blobs borrow slices that outlive the call, which
        // only reads them; `out` is writable; the other pointers may be null.
        let done = unsafe {
            CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if done == 0 {
            return None;
        }
        // SAFETY: `out` comes straight from the successful call above.
        unsafe { take(out, false) }
    }

    fn open(&self, sealed: &[u8], purpose: &str) -> Option<Vec<u8>> {
        let input = blob(sealed)?;
        let entropy = blob(purpose.as_bytes())?;
        let mut out = EMPTY;
        // SAFETY: both input blobs borrow slices that outlive the call, which
        // only reads them; `out` is writable; a null description pointer means
        // no description is allocated.
        let done = unsafe {
            CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if done == 0 {
            return None;
        }
        // SAFETY: `out` comes straight from the successful call above.
        unsafe { take(out, true) }
    }
}

/// Opens what another program of this Windows user sealed without a purpose, as
/// Chromium does with its cookie key. No question is ever put to the user.
pub(crate) fn unprotect(sealed: &[u8]) -> Option<Vec<u8>> {
    let input = blob(sealed)?;
    let mut out = EMPTY;
    // SAFETY: the input blob borrows a slice that outlives the call, which only
    // reads it; `out` is writable; the other pointers may be null.
    let done = unsafe {
        CryptUnprotectData(
            &input,
            null_mut(),
            null(),
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if done == 0 {
        return None;
    }
    // SAFETY: `out` comes straight from the successful call above.
    unsafe { take(out, true) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::NativeSecrets;
    use pulse_model::ProviderId;

    #[test]
    fn what_one_purpose_seals_only_that_purpose_opens() {
        let sealed = Dpapi.seal(b"fake-secret", "first").unwrap();
        assert!(!sealed.windows(11).any(|w| w == b"fake-secret"));
        assert_eq!(Dpapi.open(&sealed, "first").unwrap(), b"fake-secret");
        assert_eq!(Dpapi.open(&sealed, "second"), None);
        assert_eq!(Dpapi.open(b"not sealed", "first"), None);
    }

    #[test]
    fn the_real_store_keeps_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = NativeSecrets::open(dir.path().to_owned()).unwrap();
        assert!(secrets.set_key(ProviderId::V2ex, None, Some("fake-key")));
        assert_eq!(
            secrets.key(ProviderId::V2ex, None).as_deref(),
            Some("fake-key")
        );
    }
}

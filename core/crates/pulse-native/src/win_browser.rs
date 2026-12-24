//! AES-256-GCM from Windows' own cryptography (CNG), and the browser that
//! opens links.
#![allow(unsafe_code)]
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Security::Cryptography::{
        BCRYPT_AES_ALGORITHM, BCRYPT_ALG_HANDLE, BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO,
        BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION, BCRYPT_CHAIN_MODE_GCM, BCRYPT_CHAINING_MODE,
        BCRYPT_KEY_HANDLE, BCryptCloseAlgorithmProvider, BCryptDecrypt, BCryptDestroyKey,
        BCryptGenerateSymmetricKey, BCryptOpenAlgorithmProvider, BCryptSetProperty,
    },
    UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_PROGID, AssocQueryStringW},
};

const TAG: usize = 16;
const NONCE: usize = 12;
const KEY: usize = 32;

struct Algorithm(BCRYPT_ALG_HANDLE);
impl Drop for Algorithm {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful open and is closed once.
        unsafe { BCryptCloseAlgorithmProvider(self.0, 0) };
    }
}

struct Key(BCRYPT_KEY_HANDLE);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful call and is destroyed once,
        // before its algorithm, which is declared first and so dropped last.
        unsafe { BCryptDestroyKey(self.0) };
    }
}

pub(crate) fn open(key: &[u8], nonce: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    if key.len() != KEY || nonce.len() != NONCE {
        return None;
    }
    let (text, tag) = sealed.split_at_checked(sealed.len().checked_sub(TAG)?)?;
    let length = u32::try_from(text.len()).ok()?;

    let mut algorithm: BCRYPT_ALG_HANDLE = null_mut();
    // SAFETY: `algorithm` is writable, the name is a constant ending in a zero,
    // and a null provider means the default one.
    if unsafe { BCryptOpenAlgorithmProvider(&mut algorithm, BCRYPT_AES_ALGORITHM, null(), 0) } < 0 {
        return None;
    }
    let algorithm = Algorithm(algorithm);
    // SAFETY: a constant that Windows defines as text ending in a zero.
    let mode = unsafe { wide_bytes(BCRYPT_CHAIN_MODE_GCM) };
    // SAFETY: the handle is open, and `mode` is readable for its length.
    let set = unsafe {
        BCryptSetProperty(
            algorithm.0,
            BCRYPT_CHAINING_MODE,
            mode.as_ptr(),
            u32::try_from(mode.len()).ok()?,
            0,
        )
    };
    if set < 0 {
        return None;
    }
    let mut handle: BCRYPT_KEY_HANDLE = null_mut();
    // SAFETY: the handle is open, `handle` is writable, `key` is readable for
    // its length, and a null key object makes Windows allocate its own.
    let made = unsafe {
        BCryptGenerateSymmetricKey(
            algorithm.0,
            &mut handle,
            null_mut(),
            0,
            key.as_ptr(),
            KEY as u32,
            0,
        )
    };
    if made < 0 {
        return None;
    }
    let handle = Key(handle);

    // Copies, because the structure's pointers are not const.
    let (mut nonce, mut tag) = (nonce.to_vec(), tag.to_vec());
    let info = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        pbNonce: nonce.as_mut_ptr(),
        cbNonce: NONCE as u32,
        pbTag: tag.as_mut_ptr(),
        cbTag: TAG as u32,
        ..Default::default()
    };
    let mut plain = vec![0u8; text.len()];
    let mut written = 0;
    // SAFETY: the key is open; `info` points to `nonce` and `tag`, which both
    // outlive the call; input and output are each `length` bytes; no
    // initialization vector is wanted beside the nonce.
    let done = unsafe {
        BCryptDecrypt(
            handle.0,
            text.as_ptr(),
            length,
            (&raw const info).cast(),
            null_mut(),
            0,
            plain.as_mut_ptr(),
            length,
            &mut written,
            0,
        )
    };
    if done < 0 {
        return None;
    }
    plain.truncate(written as usize);
    Some(plain)
}

/// The bytes of a constant text, its final zero included.
///
/// # Safety
/// `text` must point to UTF-16 text that ends in a zero and is never freed.
unsafe fn wide_bytes(text: *const u16) -> &'static [u8] {
    let mut length = 0;
    // SAFETY: as promised above, a zero comes before the end.
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: the text and its zero have just been walked; bytes need no
    // alignment.
    unsafe { std::slice::from_raw_parts(text.cast(), (length + 1) * 2) }
}

pub(crate) fn opens_links() -> Option<String> {
    let scheme: Vec<u16> = "https\0".encode_utf16().collect();
    let mut found = [0u16; 260];
    let mut length = found.len() as u32;
    // SAFETY: the scheme ends in a zero, `found` is writable for `length`
    // characters, and no extra text is given.
    let answer = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_PROGID,
            scheme.as_ptr(),
            null(),
            found.as_mut_ptr(),
            &mut length,
        )
    };
    if answer != 0 {
        return None;
    }
    let text = found.split(|unit| *unit == 0).next()?;
    String::from_utf16(text).ok().filter(|id| !id.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    }

    /// Test cases 13 and 14 of the GCM specification (McGrew and Viega): an
    /// AES-256 key of zeros, with no text and with sixteen zeros.
    #[test]
    fn known_answers() {
        let (key, nonce) = ([0; 32], [0; 12]);
        let tag = bytes("530f8afbc74536b9a963b4f1c4cb738b");
        assert_eq!(open(&key, &nonce, &tag).unwrap(), b"");
        let sealed = bytes("cea7403d4d606b6e074ec5d3baf39d18d0d1c8a799996bf0265b98b5d48ab919");
        assert_eq!(open(&key, &nonce, &sealed).unwrap(), [0; 16]);
    }

    #[test]
    fn a_changed_byte_opens_nothing() {
        let (key, nonce) = ([0; 32], [0; 12]);
        let mut sealed = bytes("cea7403d4d606b6e074ec5d3baf39d18d0d1c8a799996bf0265b98b5d48ab919");
        sealed[0] ^= 1;
        assert_eq!(open(&key, &nonce, &sealed), None);
        assert_eq!(open(&key, &nonce, b"short"), None);
        assert_eq!(open(&key[..16], &nonce, &sealed), None);
    }
}

//! One site's cookies out of one browser's store, read where it is.
//!
//! A Chromium value opens only by the scheme the signed-in Windows user holds
//! the key to: `v10` and `v11`, AES-GCM under a key sealed with the data
//! protection API. `v20` is app-bound: the browser keeps the key from other
//! programs on purpose. Pulse leaves those closed and says so.
use base64::{Engine, engine::general_purpose::STANDARD};
use pulse_native::browser_keys::{BrowserKeys, is_locked};
use pulse_spend::support::open_in_place;
use rusqlite::{ErrorCode, Row};
use sha2::{Digest, Sha256};
use std::{fs::File, path::Path, time::Duration};

/// The browser holds the file and lets nobody else open it.
pub(crate) struct Locked;

// No Debug: this is the secret itself.
pub(crate) struct Cookie {
    pub name: String,
    /// None when the browser keeps it closed to other programs.
    pub value: Option<String>,
    /// As the store has it: with a leading dot when subdomains share it.
    pub host: String,
    pub path: String,
    pub secure: bool,
}

pub(super) fn firefox(store: &Path, host: &str) -> Result<Vec<Cookie>, Locked> {
    let sql = "SELECT name, value, host, path, isSecure FROM moz_cookies \
        WHERE host = ?1 OR host = ?2 OR substr(host, -length(?2)) = ?2";
    query(store, sql, host, |row| {
        Ok(Cookie {
            name: row.get(0)?,
            value: Some(row.get(1)?),
            host: row.get(2)?,
            path: row.get(3).unwrap_or_default(),
            secure: row.get(4).unwrap_or_default(),
        })
    })
}

pub(crate) fn chromium(
    store: &Path,
    host: &str,
    key: Option<&[u8]>,
    keys: &dyn BrowserKeys,
) -> Result<Vec<Cookie>, Locked> {
    let sql = "SELECT name, encrypted_value, host_key, path, is_secure, value FROM cookies \
        WHERE host_key = ?1 OR host_key = ?2 OR substr(host_key, -length(?2)) = ?2";
    query(store, sql, host, |row| {
        let sealed: Vec<u8> = row.get(1).unwrap_or_default();
        let host: String = row.get(2)?;
        Ok(Cookie {
            name: row.get(0)?,
            value: if sealed.is_empty() {
                Some(row.get(5)?)
            } else {
                open(&sealed, &host, key, keys)
            },
            host,
            path: row.get(3).unwrap_or_default(),
            secure: row.get(4).unwrap_or_default(),
        })
    })
}

/// Nothing when the store is not one, or has other columns.
fn query(
    store: &Path,
    sql: &str,
    host: &str,
    read: impl Fn(&Row) -> rusqlite::Result<Cookie>,
) -> Result<Vec<Cookie>, Locked> {
    match File::open(store) {
        Err(error) if is_locked(&error) => return Err(Locked),
        Err(_) => return Ok(Vec::new()),
        Ok(_) => {}
    }
    let Some(database) = open_in_place(store) else {
        return Ok(Vec::new());
    };
    let rows = || {
        database.busy_timeout(Duration::from_millis(500))?;
        database
            .prepare(sql)?
            .query_map([host, &format!(".{host}")], read)?
            .collect::<rusqlite::Result<Vec<_>>>()
    };
    match rows() {
        Ok(rows) => Ok(rows),
        Err(error)
            if matches!(
                error.sqlite_error_code(),
                Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
            ) =>
        {
            Err(Locked)
        }
        Err(_) => Ok(Vec::new()),
    }
}

/// The key of a Chromium profile folder, from its `Local State`. None when the
/// file has none, or it was sealed for somebody else.
pub(crate) fn key(user_data: &Path, keys: &dyn BrowserKeys) -> Option<Vec<u8>> {
    let state = std::fs::read(user_data.join("Local State")).ok()?;
    let state: serde_json::Value = serde_json::from_slice(&state).ok()?;
    let sealed = state.get("os_crypt")?.get("encrypted_key")?.as_str()?;
    let sealed = STANDARD.decode(sealed).ok()?;
    keys.unprotect(sealed.strip_prefix(b"DPAPI")?)
        .filter(|key| key.len() == 32)
}

/// What Chromium, or an app built on it, sealed under the key of its folder.
pub(crate) fn unseal(sealed: &[u8], key: &[u8], keys: &dyn BrowserKeys) -> Option<Vec<u8>> {
    let body = match sealed.split_first_chunk::<3>()? {
        (b"v10" | b"v11", body) => body,
        // `v20` and whatever comes after it is not Pulse's to open.
        _ => return None,
    };
    let (nonce, body) = body.split_at_checked(12)?;
    keys.open(key, nonce, body)
}

fn open(sealed: &[u8], host: &str, key: Option<&[u8]>, keys: &dyn BrowserKeys) -> Option<String> {
    let mut plain = unseal(sealed, key?, keys)?;
    // Newer stores put a hash of the host before the value.
    if plain.starts_with(&Sha256::digest(host)) {
        plain.drain(..32);
    }
    String::from_utf8(plain).ok()
}

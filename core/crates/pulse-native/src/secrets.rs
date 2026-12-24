//! `SecretStore` over `keys.dat` and `accounts.dat`.
//!
//! A port of the Mac's `APIKeyStore` and `AccountCredentialStore`. Both files
//! hold only sealed values: `keys.dat` seals each key on its own, under a
//! readable provider name, and `accounts.dat` is one sealed blob. Nothing here
//! is ever logged, and no type that holds a secret derives `Debug`.
//!
//! **Every access takes one lock file**, shared with any other Pulse process,
//! so two writers cannot undo each other and no reader holds a file open while
//! another replaces it. The wait is bounded: a hung process makes a call fail,
//! it does not freeze the app.
use crate::storage::write_atomic;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use pulse_model::{AccountKey, Instant, ProviderId};
use pulse_platform::{AccountCredentials, SecretStore, StoredLogin};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::ErrorKind,
    path::PathBuf,
    time::Duration,
};

/// Encryption tied to whoever is running Pulse. `purpose` keeps the stores
/// apart: a value sealed for one cannot be opened as another.
pub trait Sealer: Send + Sync {
    fn seal(&self, plain: &[u8], purpose: &str) -> Option<Vec<u8>>;
    fn open(&self, sealed: &[u8], purpose: &str) -> Option<Vec<u8>>;
}

const KEYS: &str = "keys.dat";
const ACCOUNTS: &str = "accounts.dat";
const LOCK: &str = "secrets.lock";
const KEY_PURPOSE: &str = "Pulse api keys";
const LOGIN_PURPOSE: &str = "Pulse account logins";
const LOCK_WAIT: Duration = Duration::from_secs(5);
const LOCK_PAUSE: Duration = Duration::from_millis(2);

/// Foundation's default `Date` encoding: seconds since 2001. `pulse-engine`
/// has the same conversion, but depending on it would bring a C library here.
mod swift_date {
    use pulse_model::Instant;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    const EPOCH: i64 = 978_307_200;

    fn seconds(at: Instant) -> f64 {
        (at.timestamp() - EPOCH) as f64 + f64::from(at.timestamp_subsec_nanos()) / 1e9
    }

    /// The fraction is split off before the epochs are added, which would
    /// otherwise round it: a date read and written back stays the same.
    fn date(seconds: f64) -> Option<Instant> {
        if !seconds.is_finite() {
            return None;
        }
        let whole = seconds.floor();
        let nanos = ((seconds - whole) * 1e9).round() as u32;
        Instant::from_timestamp(
            (whole as i64)
                .checked_add(EPOCH)?
                .checked_add(i64::from(nanos / 1_000_000_000))?,
            nanos % 1_000_000_000,
        )
    }

    /// A date as it will read back from the file. Comparing anything finer
    /// would let a renewal with the same expiry look newer than the saved one.
    pub fn as_stored(at: Instant) -> Instant {
        date(seconds(at)).unwrap_or(at)
    }

    pub fn serialize<S: Serializer>(at: &Instant, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_f64(seconds(*at))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Instant, D::Error> {
        date(f64::deserialize(from)?).ok_or_else(|| D::Error::custom("date out of range"))
    }
}

/// One login as `accounts.dat` holds it, with the field names and the date
/// format of the Mac's `AccountCredentials`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    access_token: String,
    refresh_token: String,
    #[serde(with = "swift_date")]
    expires_at: Instant,
    #[serde(skip_serializing_if = "Option::is_none")]
    account_name: Option<String>,
    #[serde(rename = "accountID", skip_serializing_if = "Option::is_none")]
    account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sign_in: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id_token: Option<String>,
}

impl Record {
    fn new(login: AccountCredentials) -> Self {
        Self {
            access_token: login.access_token,
            refresh_token: login.refresh_token,
            expires_at: login.expires_at,
            account_name: login.account_name,
            account_id: login.account_id,
            // Left out when the caller minted none, so the fallback applies.
            sign_in: Some(login.sign_in).filter(|id| !id.is_empty()),
            id_token: login.id_token,
        }
    }

    fn into_login(self) -> AccountCredentials {
        // Logins saved without a sign-in id take one from their refresh token,
        // so two passes renewing the same old login agree on it.
        let sign_in = self
            .sign_in
            .unwrap_or_else(|| derived_sign_in(&self.refresh_token));
        AccountCredentials {
            access_token: self.access_token,
            refresh_token: self.refresh_token,
            id_token: self.id_token,
            expires_at: self.expires_at,
            account_id: self.account_id,
            account_name: self.account_name,
            sign_in,
        }
    }
}

fn derived_sign_in(refresh_token: &str) -> String {
    Sha256::digest(refresh_token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Overwrite a plain buffer we own. `black_box` keeps the write from being
/// optimised away.
fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

fn trimmed(text: &str) -> &str {
    // Foundation also counts the zero-width space, which pasted keys can carry.
    text.trim_matches(|c: char| c.is_whitespace() || c == '\u{200B}')
}

fn entry(provider: ProviderId, slot: Option<&str>) -> String {
    // No provider name contains `#`, so a slot never reads another's key.
    match slot {
        Some(slot) => format!("{}#{slot}", provider.raw()),
        None => provider.raw().to_owned(),
    }
}

pub struct NativeSecrets {
    folder: PathBuf,
    sealer: Box<dyn Sealer>,
}

impl NativeSecrets {
    /// The real store. None where the system has no sealer: nothing is ever
    /// kept in the clear instead.
    #[cfg(windows)]
    pub fn open(folder: PathBuf) -> Option<Self> {
        Some(Self::with_sealer(folder, Box::new(crate::win_seal::Dpapi)))
    }

    /// The real store. None where the system has no sealer: nothing is ever
    /// kept in the clear instead.
    #[cfg(not(windows))]
    pub fn open(_folder: PathBuf) -> Option<Self> {
        None
    }

    /// A store over a given sealer, for tests.
    pub fn with_sealer(folder: PathBuf, sealer: Box<dyn Sealer>) -> Self {
        Self { folder, sealer }
    }

    /// The lock is released when the returned file is closed, which also
    /// covers a process that dies while holding it.
    fn lock(&self) -> Option<File> {
        std::fs::create_dir_all(&self.folder).ok()?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.folder.join(LOCK))
            .ok()?;
        let started = std::time::Instant::now();
        loop {
            // Named in full: newer std has an inherent `try_lock` that this
            // workspace's Rust version does not.
            match fs4::FileExt::try_lock(&file) {
                Ok(()) => return Some(file),
                Err(fs4::TryLockError::WouldBlock) if started.elapsed() < LOCK_WAIT => {
                    std::thread::sleep(LOCK_PAUSE);
                }
                Err(_) => return None,
            }
        }
    }

    /// The saved file's bytes. `Some(None)` is no file; None is a file that is
    /// there and cannot be read, which must never be treated as empty.
    fn contents(&self, name: &str) -> Option<Option<Vec<u8>>> {
        match std::fs::read(self.folder.join(name)) {
            Ok(bytes) => Some(Some(bytes)),
            Err(error) if error.kind() == ErrorKind::NotFound => Some(None),
            Err(_) => None,
        }
    }

    // Keys

    fn keys(&self) -> Option<BTreeMap<String, Vec<u8>>> {
        let Some(data) = self.contents(KEYS)? else {
            return Some(BTreeMap::new());
        };
        let text: BTreeMap<String, String> = serde_json::from_slice(&data).ok()?;
        text.into_iter()
            .map(|(name, sealed)| Some((name, STANDARD.decode(sealed).ok()?)))
            .collect()
    }

    fn save_keys(&self, keys: &BTreeMap<String, Vec<u8>>) -> bool {
        let text: BTreeMap<&str, String> = keys
            .iter()
            .map(|(name, sealed)| (name.as_str(), STANDARD.encode(sealed)))
            .collect();
        serde_json::to_vec(&text).is_ok_and(|data| write_atomic(&self.folder.join(KEYS), &data))
    }

    /// Callers hold the lock.
    fn read_entry(&self, name: &str) -> Option<Vec<u8>> {
        let sealed = self.keys()?.remove(name)?;
        self.sealer
            .open(&sealed, KEY_PURPOSE)
            .filter(|plain| !plain.is_empty())
    }

    /// Callers hold the lock. None or an empty value removes the entry.
    fn write_entry(&self, name: String, value: Option<&[u8]>) -> bool {
        let Some(mut keys) = self.keys() else {
            return false;
        };
        match value.filter(|value| !value.is_empty()) {
            Some(value) => {
                let Some(sealed) = self.sealer.seal(value, KEY_PURPOSE) else {
                    return false;
                };
                keys.insert(name, sealed);
            }
            None => {
                keys.remove(&name);
            }
        }
        self.save_keys(&keys)
    }

    fn read_key(&self, name: &str) -> Option<String> {
        String::from_utf8(self.read_entry(name)?).ok()
    }

    /// `slot` names a second credential a provider holds beside its key.
    pub fn key(&self, provider: ProviderId, slot: Option<&str>) -> Option<String> {
        let _lock = self.lock()?;
        self.read_key(&entry(provider, slot))
    }

    /// Stores a key, or removes it when it is None or blank.
    pub fn set_key(&self, provider: ProviderId, slot: Option<&str>, key: Option<&str>) -> bool {
        let Some(_lock) = self.lock() else {
            return false;
        };
        let value = key.map(|key| trimmed(key).as_bytes());
        self.write_entry(entry(provider, slot), value)
    }

    /// Puts `next` in place of `expected`, only while `expected` is still what
    /// is kept: a renewal must not overwrite a key the person has since removed
    /// or changed.
    pub fn replace_key(
        &self,
        provider: ProviderId,
        slot: Option<&str>,
        expected: &str,
        next: &str,
    ) -> bool {
        let Some(_lock) = self.lock() else {
            return false;
        };
        let name = entry(provider, slot);
        self.read_key(&name).as_deref() == Some(expected)
            && self.write_entry(name, Some(trimmed(next).as_bytes()))
    }

    // Account logins

    /// Callers hold the lock. None when the file cannot be read or opened.
    fn accounts(&self) -> Option<BTreeMap<String, Record>> {
        let Some(sealed) = self.contents(ACCOUNTS)? else {
            return Some(BTreeMap::new());
        };
        let mut plain = self.sealer.open(&sealed, LOGIN_PURPOSE)?;
        let all = serde_json::from_slice(&plain).ok();
        wipe(&mut plain);
        all
    }

    /// Callers hold the lock.
    fn save_accounts(&self, all: &BTreeMap<String, Record>) -> bool {
        let Ok(mut plain) = serde_json::to_vec(all) else {
            return false;
        };
        let sealed = self.sealer.seal(&plain, LOGIN_PURPOSE);
        wipe(&mut plain);
        sealed.is_some_and(|sealed| write_atomic(&self.folder.join(ACCOUNTS), &sealed))
    }

    /// Stores a login, or forgets one. Unconditional: signing in and out are
    /// decisions, not races. A new sign-in needs a new `sign_in` id.
    pub fn set_login(&self, account: &AccountKey, login: Option<AccountCredentials>) -> bool {
        let Some(_lock) = self.lock() else {
            return false;
        };
        let Some(mut all) = self.accounts() else {
            return false;
        };
        match login {
            Some(login) => {
                all.insert(account.id(), Record::new(login));
            }
            None => {
                all.remove(&account.id());
            }
        }
        self.save_accounts(&all)
    }
}

/// `get` and `set` address `keys.dat` by entry name: `provider` or
/// `provider#slot`.
impl SecretStore for NativeSecrets {
    fn get(&self, key: &str) -> Option<Vec<u8>> {
        let _lock = self.lock()?;
        self.read_entry(key)
    }

    fn set(&self, key: &str, value: Option<Vec<u8>>) {
        let Some(_lock) = self.lock() else {
            return;
        };
        let mut value = value;
        let kept = value
            .as_deref()
            .map(|bytes| std::str::from_utf8(bytes).map_or(bytes, |text| trimmed(text).as_bytes()));
        // The trait has no way to report a refused write.
        let _ = self.write_entry(key.to_owned(), kept);
        if let Some(value) = value.as_deref_mut() {
            wipe(value);
        }
    }

    fn login(&self, account: &AccountKey) -> StoredLogin {
        let Some(_lock) = self.lock() else {
            return StoredLogin::Unreadable;
        };
        match self.accounts() {
            None => StoredLogin::Unreadable,
            Some(mut all) => all
                .remove(&account.id())
                .map_or(StoredLogin::Absent, |record| {
                    StoredLogin::Login(record.into_login())
                }),
        }
    }

    fn renew(&self, account: &AccountKey, next: AccountCredentials) -> bool {
        let Some(_lock) = self.lock() else {
            return false;
        };
        let Some(mut all) = self.accounts() else {
            return false;
        };
        // A login that is gone stays gone.
        let Some(held) = all.remove(&account.id()) else {
            return false;
        };
        let mut compared = next.clone();
        compared.expires_at = swift_date::as_stored(next.expires_at);
        if !held.into_login().accepts_renewal(&compared) {
            return false;
        }
        all.insert(account.id(), Record::new(next));
        self.save_accounts(&all)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use chrono::{TimeDelta, TimeZone, Utc};
    use std::path::Path;

    /// A stand-in for DPAPI: bound to a user and a purpose, and no plain text
    /// in what it returns.
    #[derive(Clone, Copy)]
    struct Fake(&'static str);
    impl Fake {
        fn hash(parts: &[&[u8]]) -> Vec<u8> {
            let mut hash = Sha256::new();
            for part in parts {
                hash.update((part.len() as u64).to_le_bytes());
                hash.update(part);
            }
            hash.finalize().to_vec()
        }
        fn mask(&self, bytes: &[u8], purpose: &str) -> Vec<u8> {
            let pad = Self::hash(&[self.0.as_bytes(), purpose.as_bytes()]);
            bytes
                .iter()
                .zip(pad.iter().cycle())
                .map(|(a, b)| a ^ b)
                .collect()
        }
    }
    impl Sealer for Fake {
        fn seal(&self, plain: &[u8], purpose: &str) -> Option<Vec<u8>> {
            let mut sealed = Self::hash(&[self.0.as_bytes(), purpose.as_bytes(), plain]);
            sealed.extend(self.mask(plain, purpose));
            Some(sealed)
        }
        fn open(&self, sealed: &[u8], purpose: &str) -> Option<Vec<u8>> {
            let (tag, body) = sealed.split_at_checked(32)?;
            let plain = self.mask(body, purpose);
            (Self::hash(&[self.0.as_bytes(), purpose.as_bytes(), &plain]) == tag).then_some(plain)
        }
    }

    pub(crate) fn store(folder: &Path) -> NativeSecrets {
        NativeSecrets::with_sealer(folder.to_owned(), Box::new(Fake("me")))
    }
    fn other_user(folder: &Path) -> NativeSecrets {
        NativeSecrets::with_sealer(folder.to_owned(), Box::new(Fake("someone else")))
    }
    fn folder() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }
    fn at(seconds: i64) -> Instant {
        Utc.timestamp_opt(1_800_000_000 + seconds, 123_456_789)
            .unwrap()
    }
    fn login(token: &str, sign_in: &str, expires: i64) -> AccountCredentials {
        AccountCredentials {
            access_token: format!("fake-access-{token}"),
            refresh_token: format!("fake-refresh-{token}"),
            id_token: Some("fake-id-token".into()),
            expires_at: at(expires),
            account_id: Some("fake-account".into()),
            account_name: Some("Fake Name".into()),
            sign_in: sign_in.into(),
        }
    }
    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::JetBrainsAI)
    }
    fn held(store: &NativeSecrets, account: &AccountKey) -> AccountCredentials {
        match store.login(account) {
            StoredLogin::Login(login) => login,
            _ => panic!("no login"),
        }
    }
    fn contains(bytes: &[u8], text: &str) -> bool {
        bytes.windows(text.len()).any(|w| w == text.as_bytes())
    }

    #[test]
    fn keys_round_trip_with_slots_and_trimming() {
        let dir = folder();
        let secrets = store(dir.path());
        let id = ProviderId::OpenCodeGo;
        assert_eq!(secrets.key(id, None), None);
        assert!(secrets.set_key(id, None, Some("  fake-key\r\n\u{200B}")));
        assert!(secrets.set_key(id, Some("console"), Some("fake-cookie")));
        assert!(secrets.set_key(ProviderId::V2ex, None, Some("fake-other")));
        let again = store(dir.path());
        assert_eq!(again.key(id, None).as_deref(), Some("fake-key"));
        assert_eq!(
            again.key(id, Some("console")).as_deref(),
            Some("fake-cookie")
        );
        assert_eq!(
            again.get("openCodeGo#console"),
            Some(b"fake-cookie".to_vec())
        );
        assert!(again.set_key(id, None, Some(" \n")));
        assert_eq!(again.key(id, None), None);
        again.set("openCodeGo#console", None);
        assert_eq!(again.key(id, Some("console")), None);
        assert_eq!(
            again.key(ProviderId::V2ex, None).as_deref(),
            Some("fake-other")
        );
        again.set("v2ex", Some(b" fake-set \n".to_vec()));
        assert_eq!(
            again.key(ProviderId::V2ex, None).as_deref(),
            Some("fake-set")
        );
    }

    #[test]
    fn neither_file_holds_a_plain_secret() {
        let dir = folder();
        let secrets = store(dir.path());
        assert!(secrets.set_key(ProviderId::V2ex, None, Some("fake-plain-key")));
        assert!(secrets.set_login(&account(), Some(login("one", "s1", 0))));
        let keys = std::fs::read(dir.path().join(KEYS)).unwrap();
        assert!(!contains(&keys, "fake-plain-key"));
        assert!(!contains(&keys, &STANDARD.encode("fake-plain-key")));
        let accounts = std::fs::read(dir.path().join(ACCOUNTS)).unwrap();
        for plain in ["fake-access", "fake-refresh", "fake-id-token", "Fake Name"] {
            assert!(!contains(&accounts, plain));
        }
    }

    #[test]
    fn another_user_or_purpose_opens_nothing() {
        let dir = folder();
        let secrets = store(dir.path());
        assert!(secrets.set_key(ProviderId::V2ex, None, Some("fake-key")));
        assert!(secrets.set_login(&account(), Some(login("one", "s1", 0))));
        let before = std::fs::read(dir.path().join(ACCOUNTS)).unwrap();

        let stranger = other_user(dir.path());
        assert_eq!(stranger.key(ProviderId::V2ex, None), None);
        assert!(matches!(
            stranger.login(&account()),
            StoredLogin::Unreadable
        ));
        assert!(!stranger.set_login(&account(), None));
        assert!(!stranger.renew(&account(), login("two", "s1", 100)));
        assert_eq!(std::fs::read(dir.path().join(ACCOUNTS)).unwrap(), before);

        let sealed = Fake("me").seal(b"fake", KEY_PURPOSE).unwrap();
        assert_eq!(Fake("me").open(&sealed, LOGIN_PURPOSE), None);
    }

    #[test]
    fn a_damaged_file_is_left_as_it_is() {
        let dir = folder();
        let secrets = store(dir.path());
        let id = ProviderId::V2ex;
        for damaged in [&b"not json"[..], b"", br#"{"v2ex":"%%%"}"#] {
            std::fs::write(dir.path().join(KEYS), damaged).unwrap();
            assert_eq!(secrets.key(id, None), None);
            assert!(!secrets.set_key(id, None, Some("fake-key")));
            assert!(!secrets.set_key(id, None, None));
            assert!(!secrets.replace_key(id, None, "fake-key", "fake-next"));
            secrets.set("v2ex", Some(b"fake-key".to_vec()));
            assert_eq!(std::fs::read(dir.path().join(KEYS)).unwrap(), damaged);
        }
        let wrong_shape = Fake("me").seal(b"[]", LOGIN_PURPOSE).unwrap();
        for damaged in [&b"short"[..], b"", &wrong_shape] {
            std::fs::write(dir.path().join(ACCOUNTS), damaged).unwrap();
            assert!(matches!(secrets.login(&account()), StoredLogin::Unreadable));
            assert!(!secrets.set_login(&account(), Some(login("one", "s1", 0))));
            assert!(!secrets.set_login(&account(), None));
            assert!(!secrets.renew(&account(), login("two", "s1", 100)));
            assert_eq!(std::fs::read(dir.path().join(ACCOUNTS)).unwrap(), damaged);
        }
    }

    #[test]
    fn a_key_is_replaced_only_while_it_is_the_expected_one() {
        let dir = folder();
        let secrets = store(dir.path());
        let id = ProviderId::DeepSeek;
        assert!(!secrets.replace_key(id, None, "fake-old", "fake-new"));
        assert_eq!(secrets.key(id, None), None);
        assert!(secrets.set_key(id, None, Some("fake-old")));
        assert!(!secrets.replace_key(id, None, "fake-wrong", "fake-new"));
        assert!(secrets.replace_key(id, None, "fake-old", "fake-new"));
        assert!(!secrets.replace_key(id, None, "fake-old", "fake-late"));
        assert_eq!(secrets.key(id, None).as_deref(), Some("fake-new"));
    }

    #[test]
    fn logins_are_kept_apart_and_absent_is_not_unreadable() {
        let dir = folder();
        let secrets = store(dir.path());
        let second = AccountKey {
            provider: ProviderId::Codex,
            slot: "fake-slot".into(),
        };
        assert!(matches!(secrets.login(&account()), StoredLogin::Absent));
        assert!(secrets.set_login(&account(), Some(login("one", "s1", 0))));
        assert!(secrets.set_login(&second, Some(login("two", "s2", 0))));
        let back = held(&store(dir.path()), &account());
        assert_eq!(back.access_token, "fake-access-one");
        assert_eq!(back.id_token.as_deref(), Some("fake-id-token"));
        assert_eq!(back.account_name.as_deref(), Some("Fake Name"));
        assert_eq!(back.sign_in, "s1");
        assert!(secrets.set_login(&account(), None));
        assert!(matches!(secrets.login(&account()), StoredLogin::Absent));
        assert_eq!(held(&secrets, &second).sign_in, "s2");
    }

    #[test]
    fn a_renewal_replaces_only_the_login_it_renewed() {
        let dir = folder();
        let secrets = store(dir.path());
        let key = account();
        assert!(secrets.set_login(&key, Some(login("one", "s1", 100))));
        assert!(!secrets.renew(&key, login("older", "s1", 50)));
        assert!(!secrets.renew(&key, login("same", "s1", 100)));
        let mut stranger = login("other", "s1", 200);
        stranger.account_id = Some("fake-other-account".into());
        assert!(!secrets.renew(&key, stranger));
        assert!(secrets.renew(&key, login("two", "s1", 200)));
        assert_eq!(held(&secrets, &key).access_token, "fake-access-two");

        // Signed in again since the renewal left.
        assert!(secrets.set_login(&key, Some(login("new", "s2", 10))));
        assert!(!secrets.renew(&key, login("late", "s1", 500)));
        assert_eq!(held(&secrets, &key).access_token, "fake-access-new");

        // Signed out since the renewal left.
        assert!(secrets.set_login(&key, None));
        assert!(!secrets.renew(&key, login("late", "s2", 500)));
        assert!(matches!(secrets.login(&key), StoredLogin::Absent));
    }

    #[test]
    fn a_login_from_the_mac_without_a_sign_in_id_can_be_renewed() {
        let dir = folder();
        let secrets = store(dir.path());
        let json = br#"{"jetBrainsAI":{"accessToken":"fake-a","refreshToken":"abc","expiresAt":800000000.5,"accountID":"fake-id"}}"#;
        let sealed = Fake("me").seal(json, LOGIN_PURPOSE).unwrap();
        std::fs::write(dir.path().join(ACCOUNTS), sealed).unwrap();
        let old = held(&secrets, &account());
        // SHA-256 of "abc", as the Mac derives it.
        assert_eq!(
            old.sign_in,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(old.expires_at.timestamp(), 800_000_000 + 978_307_200);
        assert_eq!(old.account_id.as_deref(), Some("fake-id"));
        let mut next = old.clone();
        next.refresh_token = "fake-rotated".into();
        next.expires_at += TimeDelta::hours(1);
        assert!(secrets.renew(&account(), next));
        assert_eq!(held(&secrets, &account()).sign_in, old.sign_in);
    }

    #[test]
    fn the_file_uses_the_mac_field_names() {
        let dir = folder();
        assert!(store(dir.path()).set_login(&account(), Some(login("one", "s1", 0))));
        let sealed = std::fs::read(dir.path().join(ACCOUNTS)).unwrap();
        let plain = Fake("me").open(&sealed, LOGIN_PURPOSE).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&plain).unwrap();
        let names: Vec<&str> = json["jetBrainsAI"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        for name in [
            "accessToken",
            "refreshToken",
            "expiresAt",
            "accountName",
            "accountID",
            "signIn",
            "idToken",
        ] {
            assert!(names.contains(&name), "{name}");
        }
        assert_eq!(names.len(), 7);
    }

    #[test]
    fn writers_on_many_threads_lose_nothing() {
        let dir = folder();
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let path = dir.path();
                scope.spawn(move || {
                    // A store each, as two processes would have.
                    let secrets = store(path);
                    for item in 0..5 {
                        let slot = format!("{thread}-{item}");
                        assert!(secrets.set_key(ProviderId::V2ex, Some(&slot), Some("fake")));
                        let key = AccountKey {
                            provider: ProviderId::Codex,
                            slot,
                        };
                        assert!(secrets.set_login(&key, Some(login("t", "s", 0))));
                    }
                });
            }
        });
        let secrets = store(dir.path());
        assert_eq!(secrets.keys().unwrap().len(), 40);
        assert_eq!(secrets.accounts().unwrap().len(), 40);
    }

    #[test]
    fn a_lock_held_elsewhere_fails_the_call_instead_of_hanging() {
        let dir = folder();
        let secrets = store(dir.path());
        assert!(secrets.set_key(ProviderId::V2ex, None, Some("fake-key")));
        let held = secrets.lock().unwrap();
        let started = std::time::Instant::now();
        assert!(!store(dir.path()).set_key(ProviderId::V2ex, None, Some("fake-next")));
        assert!(started.elapsed() >= LOCK_WAIT);
        drop(held);
        assert_eq!(
            secrets.key(ProviderId::V2ex, None).as_deref(),
            Some("fake-key")
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn there_is_no_store_without_a_system_sealer() {
        let dir = folder();
        assert!(NativeSecrets::open(dir.path().to_owned()).is_none());
    }
}

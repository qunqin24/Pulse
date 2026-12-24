//! Platform capabilities. Replay has no dependency on a live network or filesystem.
use async_trait::async_trait;
use chrono::TimeZone;
use pulse_model::{AccountKey, Instant, Unavailability};
use std::{
    any::{Any, TypeId},
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
#[cfg(target_os = "macos")]
pub mod mac;
pub mod replay;
pub mod system;

/// A path as text with `/` between its parts on every system. Matching,
/// splitting and stored keys use this, never the path's own separators.
pub fn path_text(path: &Path) -> String {
    slashed(&path.to_string_lossy(), cfg!(windows))
}

/// `path_text` for a path some tool wrote down. Windows accepts `\` and `/`,
/// a drive letter in either case, a `\\?\` prefix and, from file addresses,
/// a `/` before the drive. Elsewhere `\` is an ordinary character.
pub fn slashed(text: &str, windows: bool) -> String {
    if !windows {
        return text.to_owned();
    }
    let text = text.replace('\\', "/");
    if let Some(share) = text.strip_prefix("//?/UNC/") {
        return format!("//{share}");
    }
    let bare = text.strip_prefix("//?/").unwrap_or(&text);
    let bare = bare
        .strip_prefix('/')
        .filter(|rest| has_drive(rest))
        .unwrap_or(bare);
    if !has_drive(bare) {
        return text;
    }
    let (drive, rest) = bare.split_at(1);
    format!("{}{rest}", drive.to_ascii_uppercase())
}

/// Whether slashed text starts at a Windows drive, as `C:/` does.
pub fn has_drive(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes.get(1) == Some(&b':')
        && bytes.get(2).is_none_or(|byte| *byte == b'/')
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn windows_paths_have_one_spelling() {
        for text in [
            r"C:\Users\me\Code",
            r"c:\Users/me\Code",
            "/c:/Users/me/Code",
            r"\\?\C:\Users\me\Code",
        ] {
            assert_eq!(slashed(text, true), "C:/Users/me/Code", "{text}");
        }
        assert_eq!(slashed(r"\\host\share\a", true), "//host/share/a");
        assert_eq!(slashed(r"\\?\UNC\host\share\a", true), "//host/share/a");
        assert_eq!(slashed("/home/me", true), "/home/me");
        assert_eq!(slashed(r"C:\a", false), r"C:\a");
        assert!(!has_drive("vscode-remote://host"));
    }
}

pub type Headers = BTreeMap<String, String>;
// Never derive Debug for requests, responses, command lines or secret storage.
#[derive(Clone)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Headers,
    pub body: Option<Vec<u8>>,
    pub timeout: Duration,
}
impl Request {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: "GET".into(),
            url: url.into(),
            headers: Headers::new(),
            body: None,
            timeout: Duration::from_secs(15),
        }
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}
pub struct Response {
    pub status: u16,
    pub headers: Headers,
    pub body: Vec<u8>,
}
#[async_trait]
pub trait Http: Send + Sync {
    /// A single exchange; no redirect or cookie handling.
    async fn send(&self, request: Request) -> Result<Response, Unavailability>;
}
#[async_trait]
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
    fn zone(&self) -> chrono_tz::Tz {
        chrono_tz::UTC
    }
    fn local_day(&self, at: Instant) -> chrono::NaiveDate {
        at.with_timezone(&self.zone()).date_naive()
    }
    /// Like DateFormatter, prefer the second occurrence of a repeated wall time.
    fn local_instant(&self, local: chrono::NaiveDateTime) -> Option<Instant> {
        self.zone()
            .from_local_datetime(&local)
            .latest()
            .map(|t| t.to_utc())
    }
    /// Resolve a calendar label in the platform's local time zone.
    fn start_of_day(&self, day: chrono::NaiveDate) -> Option<Instant> {
        let zone = self.zone();
        let start = day.and_hms_opt(0, 0, 0)?;
        // Some civil days skip midnight. Never advance into a different day.
        (0..1440).find_map(|minute| {
            let local = start.checked_add_signed(chrono::TimeDelta::minutes(minute))?;
            zone.from_local_datetime(&local)
                .earliest()
                .map(|t| t.to_utc())
        })
    }
    async fn sleep(&self, delay: Duration);
}
pub trait Files: Send + Sync {
    fn read(&self, path: &Path) -> Option<Vec<u8>>;
    fn length(&self, path: &Path) -> Option<u64> {
        Some(self.read(path)?.len() as u64)
    }
    /// Stable file identity across appends; changes when the file is replaced.
    fn identity(&self, _path: &Path) -> Option<u64> {
        None
    }
    fn read_range(&self, path: &Path, offset: u64, limit: usize) -> Option<Vec<u8>> {
        let data = self.read(path)?;
        copy_range(&data, offset, limit)
    }
    fn list(&self, path: &Path) -> Vec<PathBuf>;
    fn exists(&self, path: &Path) -> bool;
    fn modified(&self, path: &Path) -> Option<Instant>;
    fn canonical(&self, path: &Path) -> PathBuf {
        path.to_owned()
    }
    fn is_file(&self, path: &Path) -> bool {
        self.modified(path).is_some()
    }
    /// The path itself is a symbolic link, wherever it leads.
    fn is_link(&self, _path: &Path) -> bool {
        false
    }
    /// Where SQLite can open this file in place, with its write-ahead log.
    /// None for files that exist only in memory.
    fn on_disk(&self, _path: &Path) -> Option<PathBuf> {
        None
    }
}
fn copy_range(data: &[u8], offset: u64, limit: usize) -> Option<Vec<u8>> {
    let tail = data.get(usize::try_from(offset).ok()?..)?;
    Some(tail.get(..limit).unwrap_or(tail).to_vec())
}
/// Writes are confined to Pulse's own data, never a provider's files.
pub trait Storage: Send + Sync {
    fn load(&self, name: &str) -> Option<Vec<u8>>;
    fn save(&self, name: &str, bytes: Option<Vec<u8>>) -> bool;
    fn metadata(&self, _name: &str) -> Option<(u64, Instant)> {
        None
    }
}
pub trait Paths: Send + Sync {
    fn home(&self) -> &Path;
    fn pulse_data(&self) -> &Path;
    fn config(&self, tool: &str) -> Option<&Path>;
    /// The folder a tool was moved to, else `usual` under the home folder.
    fn tool_folder(&self, tool: &str, usual: &str) -> PathBuf {
        self.config(tool)
            .map_or_else(|| self.home().join(usual), Path::to_owned)
    }
    /// Windows' `%APPDATA%`. None elsewhere, which is how a reader tells that
    /// there are Windows places to look in as well.
    fn roaming_data(&self) -> Option<&Path> {
        None
    }
    /// Windows' `%LOCALAPPDATA%`.
    fn local_data(&self) -> Option<&Path> {
        None
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Command {
    pub command: String,
    pub arguments: Vec<String>,
    pub stdin: Option<Vec<u8>>,
}
pub struct Output {
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum ProcessError {
    Missing,
    TimedOut,
    Failed,
}
/// A single child with line-delimited replies. The caller supplies the exact
/// stdin bytes, including newlines, and owns response-id matching.
#[async_trait]
pub trait ProcessSession: Send {
    async fn write(&mut self, bytes: &[u8]) -> Result<(), ProcessError>;
    async fn read_line(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, ProcessError>;
    fn exit_code(&self) -> Option<i32>;
}
/// A program of this user that is running, and where it can be reached here.
// No Debug: a command line may carry a token.
#[derive(Clone)]
pub struct LocalServer {
    /// Its process id.
    pub id: u32,
    /// The program's file.
    pub program: PathBuf,
    /// As it was started. None when the system would not say.
    pub command_line: Option<String>,
    /// The ports of this computer it listens on.
    pub ports: Vec<u16>,
}
#[async_trait]
pub trait Processes: Send + Sync {
    /// The programs of this user whose file name starts with `name`, asked of
    /// the system itself. None where it has to be asked through a tool (`ps`
    /// and `lsof` on the Mac).
    async fn local_servers(&self, _name: &str) -> Option<Vec<LocalServer>> {
        None
    }
    /// Skip CLI routes that might otherwise open an interactive sign-in page.
    fn network_offline(&self) -> bool {
        false
    }
    /// A timed-out permission dialog should not be raised again on every refresh.
    /// Scripted process replies never present a dialog.
    fn may_prompt(&self) -> bool {
        false
    }
    fn find(&self, command: &str) -> Option<PathBuf>;
    async fn run(&self, command: Command, timeout: Duration) -> Result<Output, ProcessError>;
    async fn start(&self, _command: Command) -> Result<Box<dyn ProcessSession>, ProcessError> {
        Err(ProcessError::Failed)
    }
    async fn run_bounded(
        &self,
        command: Command,
        timeout: Duration,
        ceiling: usize,
        may_start: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<Output, ProcessError> {
        if !may_start() {
            return Err(ProcessError::Failed);
        }
        let mut output = self.run(command, timeout).await?;
        output.stdout.truncate(ceiling);
        output.stderr.truncate(ceiling);
        Ok(output)
    }
}
/// Pulse-managed OAuth login. The platform supplies the stable sign-in ID
/// (including the legacy fallback) and keeps the on-disk format private.
#[derive(Clone)]
pub struct AccountCredentials {
    pub access_token: String,
    pub refresh_token: String,
    pub id_token: Option<String>,
    pub expires_at: Instant,
    pub account_id: Option<String>,
    pub account_name: Option<String>,
    pub sign_in: String,
}
impl AccountCredentials {
    pub fn accepts_renewal(&self, next: &Self) -> bool {
        self.expires_at < next.expires_at
            && self.sign_in == next.sign_in
            && !matches!((&self.account_id, &next.account_id), (Some(a), Some(b)) if a != b)
    }
}
#[derive(Clone)]
pub enum StoredLogin {
    Absent,
    Unreadable,
    Login(AccountCredentials),
}
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Option<Vec<u8>>;
    fn set(&self, key: &str, value: Option<Vec<u8>>);
    fn login(&self, account: &AccountKey) -> StoredLogin;
    /// Check `accepts_renewal` and replace the held login atomically.
    /// A late response must never undo sign-out or replace another sign-in.
    fn renew(&self, account: &AccountKey, next: AccountCredentials) -> bool;
}
pub trait Notifier: Send + Sync {
    fn notify(&self, event: &str);
}
pub trait LaunchMemo: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: Option<String>);
}
/// Long-lived handles and synchronization state belonging to one environment.
/// Unlike `LaunchMemo`, this owns resources which cannot be serialized.
/// Do not put an `Env` or a clone of this container in one of its own slots.
#[derive(Default)]
pub struct RuntimeState(Mutex<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>);
impl RuntimeState {
    /// Use a distinct private type per service. The caller owns account scoping.
    pub fn shared<T: Default + Send + Sync + 'static>(&self) -> Arc<T> {
        let mut slots = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let slot = slots
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Arc::new(T::default()));
        slot.clone().downcast::<T>().unwrap_or_default()
    }
}
#[derive(Clone)]
pub struct Env {
    pub runtime: Arc<RuntimeState>,
    pub trace_id: fn() -> String,
    /// As Warp names the system: "macOS" or "Windows".
    pub os_name: &'static str,
    pub os_version: String,
    pub app_version: String,
    pub http: Arc<dyn Http>,
    pub clock: Arc<dyn Clock>,
    pub files: Arc<dyn Files>,
    pub paths: Arc<dyn Paths>,
    pub processes: Arc<dyn Processes>,
    pub secrets: Arc<dyn SecretStore>,
    pub notifier: Arc<dyn Notifier>,
    pub storage: Arc<dyn Storage>,
    pub memo: Arc<dyn LaunchMemo>,
}

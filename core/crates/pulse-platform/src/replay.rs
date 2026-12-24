use super::*;
use chrono::TimeDelta;
use std::{
    collections::{BTreeSet, VecDeque},
    sync::{Mutex, MutexGuard},
};
use url::{Url, form_urlencoded};

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn params(query: &[u8]) -> Vec<(String, String)> {
    let mut pairs: Vec<_> = form_urlencoded::parse(query).into_owned().collect();
    pairs.sort();
    pairs
}
fn same_url(a: &str, b: &str) -> bool {
    let (Ok(mut x), Ok(mut y)) = (Url::parse(a), Url::parse(b)) else {
        return false;
    };
    if params(x.query().unwrap_or_default().as_bytes())
        != params(y.query().unwrap_or_default().as_bytes())
    {
        return false;
    }
    x.set_query(None);
    y.set_query(None);
    x == y
}
fn same_body(a: &Request, b: &Request) -> bool {
    let (Some(x), Some(y)) = (&a.body, &b.body) else {
        return a.body == b.body;
    };
    let content = a
        .header("Content-Type")
        .or_else(|| b.header("Content-Type"))
        .unwrap_or_default();
    match content
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "application/json" => {
            matches!((serde_json::from_slice::<serde_json::Value>(x),serde_json::from_slice::<serde_json::Value>(y)),(Ok(l),Ok(r)) if l==r)
        }
        "application/x-www-form-urlencoded" => params(x) == params(y),
        _ => x == y,
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Difference {
    Method,
    Url,
    Header,
    Body,
    ExtraRequest,
    MissingRequest,
    Command,
    MissingCommand,
}
pub fn compare(expected: &Request, actual: &Request) -> Result<(), Difference> {
    if expected.method != actual.method {
        return Err(Difference::Method);
    }
    if !same_url(&expected.url, &actual.url) {
        return Err(Difference::Url);
    }
    if expected
        .headers
        .iter()
        .any(|(name, value)| actual.header(name) != Some(value.as_str()))
    {
        return Err(Difference::Header);
    }
    if !same_body(expected, actual) {
        return Err(Difference::Body);
    }
    Ok(())
}
pub type Exchange = (Request, Result<Response, Unavailability>);
#[derive(Default)]
struct Tape {
    pending: VecDeque<Exchange>,
    requests: Vec<Request>,
    failure: Option<(usize, Difference)>,
}
#[derive(Default)]
pub struct ReplayHttp(Mutex<Tape>);
impl ReplayHttp {
    pub fn new(exchanges: Vec<Exchange>) -> Self {
        Self(Mutex::new(Tape {
            pending: exchanges.into(),
            ..Tape::default()
        }))
    }
    pub fn finish(&self) -> Result<Vec<Request>, (usize, Difference)> {
        let tape = locked(&self.0);
        if let Some(error) = tape.failure {
            return Err(error);
        }
        if !tape.pending.is_empty() {
            return Err((tape.requests.len() + 1, Difference::MissingRequest));
        }
        Ok(tape.requests.clone())
    }
}
#[async_trait]
impl Http for ReplayHttp {
    async fn send(&self, request: Request) -> Result<Response, Unavailability> {
        let mut tape = locked(&self.0);
        let index = tape.requests.len() + 1;
        if tape.failure.is_some() {
            return Err(Unavailability::Unreachable);
        }
        let result = tape
            .pending
            .pop_front()
            .ok_or(Difference::ExtraRequest)
            .and_then(|(expected, reply)| compare(&expected, &request).map(|()| reply));
        tape.requests.push(request);
        result.unwrap_or_else(|diff| {
            tape.failure = Some((index, diff));
            Err(Unavailability::Unreachable)
        })
    }
}
pub struct FixedClock(Mutex<Instant>, bool, chrono_tz::Tz);
impl FixedClock {
    pub fn new(now: Instant) -> Self {
        Self(Mutex::new(now), true, chrono_tz::UTC)
    }
    pub fn in_zone(now: Instant, zone: chrono_tz::Tz) -> Self {
        Self(Mutex::new(now), true, zone)
    }
    /// Swift parity steps fix `now` across retries. Only `advance` moves it.
    pub fn frozen(now: Instant) -> Self {
        Self(Mutex::new(now), false, chrono_tz::UTC)
    }
    pub fn advance(&self, delta: TimeDelta) -> bool {
        let mut at = locked(&self.0);
        let Some(next) = at.checked_add_signed(delta) else {
            return false;
        };
        *at = next;
        true
    }
}
#[async_trait]
impl Clock for FixedClock {
    fn now(&self) -> Instant {
        *locked(&self.0)
    }
    fn zone(&self) -> chrono_tz::Tz {
        self.2
    }
    async fn sleep(&self, delay: Duration) {
        if !self.1 {
            return;
        }
        if let Ok(d) = TimeDelta::from_std(delay) {
            self.advance(d);
        }
    }
}
#[derive(Default)]
pub struct MemoryFiles(pub BTreeMap<PathBuf, (Vec<u8>, Instant)>);
impl Files for MemoryFiles {
    fn length(&self, path: &Path) -> Option<u64> {
        Some(self.0.get(path)?.0.len() as u64)
    }
    fn read_range(&self, path: &Path, offset: u64, limit: usize) -> Option<Vec<u8>> {
        copy_range(&self.0.get(path)?.0, offset, limit)
    }
    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        self.0.get(path).map(|(data, _)| data.clone())
    }
    fn modified(&self, path: &Path) -> Option<Instant> {
        self.0.get(path).map(|(_, at)| *at)
    }
    fn exists(&self, path: &Path) -> bool {
        self.0.keys().any(|p| p.starts_with(path))
    }
    fn list(&self, path: &Path) -> Vec<PathBuf> {
        self.0
            .keys()
            .filter_map(|p| Some(path.join(p.strip_prefix(path).ok()?.components().next()?)))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}
pub struct FixedPaths {
    pub home: PathBuf,
    pub data: PathBuf,
    pub configs: BTreeMap<String, PathBuf>,
}
impl Paths for FixedPaths {
    fn home(&self) -> &Path {
        &self.home
    }
    fn pulse_data(&self) -> &Path {
        &self.data
    }
    fn config(&self, tool: &str) -> Option<&Path> {
        self.configs.get(tool).map(PathBuf::as_path)
    }
}
/// `FixedPaths` as they are on Windows, with its two app data folders in their
/// usual places.
pub struct WindowsPaths {
    paths: FixedPaths,
    roaming: PathBuf,
    local: PathBuf,
}
impl WindowsPaths {
    pub fn new(home: impl Into<PathBuf>, data: impl Into<PathBuf>) -> Self {
        let home = home.into();
        Self {
            roaming: home.join("AppData/Roaming"),
            local: home.join("AppData/Local"),
            paths: FixedPaths {
                home,
                data: data.into(),
                configs: Default::default(),
            },
        }
    }
    pub fn moved(mut self, tool: &str, to: impl Into<PathBuf>) -> Self {
        self.paths.configs.insert(tool.into(), to.into());
        self
    }
}
impl Paths for WindowsPaths {
    fn home(&self) -> &Path {
        self.paths.home()
    }
    fn pulse_data(&self) -> &Path {
        self.paths.pulse_data()
    }
    fn config(&self, tool: &str) -> Option<&Path> {
        self.paths.config(tool)
    }
    fn roaming_data(&self) -> Option<&Path> {
        Some(&self.roaming)
    }
    fn local_data(&self) -> Option<&Path> {
        Some(&self.local)
    }
}
pub struct Invocation {
    pub command: Command,
    pub result: Result<Output, ProcessError>,
    pub duration: Duration,
}
#[derive(Default)]
struct ProcessTape {
    pending: VecDeque<Invocation>,
    actual: Vec<Command>,
    expected: Vec<Command>,
    failed: bool,
}
#[derive(Default)]
pub struct ReplayProcesses(Arc<Mutex<ProcessTape>>);
impl ReplayProcesses {
    pub fn matches_so_far(&self, commands: &[Command]) -> bool {
        let t = locked(&self.0);
        !t.failed && t.actual == commands && t.actual == t.expected
    }
    pub fn new(script: Vec<Invocation>) -> Self {
        Self(Arc::new(Mutex::new(ProcessTape {
            pending: script.into(),
            ..ProcessTape::default()
        })))
    }
    pub fn finish(&self) -> Result<Vec<Command>, Difference> {
        let t = locked(&self.0);
        if t.failed || t.actual != t.expected {
            return Err(Difference::Command);
        }
        if !t.pending.is_empty() {
            return Err(Difference::MissingCommand);
        }
        Ok(t.actual.clone())
    }
}
struct ReplaySession {
    tape: Arc<Mutex<ProcessTape>>,
    index: usize,
    lines: VecDeque<Vec<u8>>,
    duration: Duration,
    status: Option<i32>,
    eof: bool,
}
#[async_trait]
impl ProcessSession for ReplaySession {
    async fn write(&mut self, bytes: &[u8]) -> Result<(), ProcessError> {
        let mut t = locked(&self.tape);
        let ProcessTape {
            actual, expected, ..
        } = &mut *t;
        let Some(cmd) = actual.get_mut(self.index) else {
            t.failed = true;
            return Err(ProcessError::Failed);
        };
        let written = cmd.stdin.get_or_insert_with(Vec::new);
        written.extend_from_slice(bytes);
        if !expected
            .get(self.index)
            .and_then(|c| c.stdin.as_ref())
            .is_some_and(|input| input.starts_with(written))
        {
            t.failed = true;
            return Err(ProcessError::Failed);
        }
        Ok(())
    }
    async fn read_line(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, ProcessError> {
        if self.status.is_none() || self.duration > timeout {
            return Err(ProcessError::TimedOut);
        }
        let line = self.lines.pop_front();
        self.eof = line.is_none();
        Ok(line)
    }
    fn exit_code(&self) -> Option<i32> {
        self.status.filter(|_| self.eof)
    }
}
#[async_trait]
impl Processes for ReplayProcesses {
    fn find(&self, command: &str) -> Option<PathBuf> {
        locked(&self.0)
            .pending
            .iter()
            .any(|i| i.command.command == command)
            .then(|| command.into())
    }
    async fn run(&self, command: Command, timeout: Duration) -> Result<Output, ProcessError> {
        let mut t = locked(&self.0);
        t.actual.push(command.clone());
        let Some(i) = t.pending.pop_front().filter(|i| i.command == command) else {
            t.failed = true;
            return Err(ProcessError::Missing);
        };
        t.expected.push(i.command);
        if i.duration > timeout {
            Err(ProcessError::TimedOut)
        } else {
            i.result
        }
    }
    async fn start(&self, command: Command) -> Result<Box<dyn ProcessSession>, ProcessError> {
        let mut t = locked(&self.0);
        let index = t.actual.len();
        let Some(invocation) = t.pending.pop_front().filter(|i| {
            command.stdin.is_none()
                && command.command == i.command.command
                && command.arguments == i.command.arguments
        }) else {
            t.failed = true;
            return Err(ProcessError::Missing);
        };
        t.actual.push(command);
        t.expected.push(invocation.command);
        let (status, lines) = match invocation.result {
            Err(ProcessError::TimedOut) => (None, VecDeque::new()),
            Err(e) => return Err(e),
            // Swift reports a failed helper before it consumes any RPC replies.
            Ok(output) if output.exit_code != 0 => (Some(output.exit_code), VecDeque::new()),
            Ok(output) => {
                let lines = output
                    .stdout
                    .split_inclusive(|b| *b == b'\n')
                    .filter_map(|line| line.strip_suffix(b"\n").map(<[u8]>::to_vec))
                    .collect();
                (Some(output.exit_code), lines)
            }
        };
        Ok(Box::new(ReplaySession {
            tape: self.0.clone(),
            index,
            lines,
            duration: invocation.duration,
            status,
            eof: false,
        }))
    }
}
#[derive(Default)]
pub struct MemoryMemo(Mutex<BTreeMap<String, String>>);
impl MemoryMemo {
    pub fn snapshot(&self) -> BTreeMap<String, String> {
        locked(&self.0).clone()
    }
}
impl LaunchMemo for MemoryMemo {
    fn get(&self, key: &str) -> Option<String> {
        locked(&self.0).get(key).cloned()
    }
    fn set(&self, key: &str, value: Option<String>) {
        update(&self.0, key, value)
    }
}
fn update<T>(map: &Mutex<BTreeMap<String, T>>, key: &str, value: Option<T>) {
    let mut values = locked(map);
    if let Some(v) = value {
        values.insert(key.into(), v);
    } else {
        values.remove(key);
    }
}
#[derive(Default)]
pub struct MemoryStore {
    values: Mutex<BTreeMap<String, Vec<u8>>>,
    logins: Mutex<BTreeMap<String, StoredLogin>>,
}
impl MemoryStore {
    pub fn set_login(&self, account: &AccountKey, login: StoredLogin) {
        locked(&self.logins).insert(account.id(), login);
    }
}
impl SecretStore for MemoryStore {
    fn get(&self, key: &str) -> Option<Vec<u8>> {
        locked(&self.values).get(key).cloned()
    }
    fn set(&self, key: &str, value: Option<Vec<u8>>) {
        update(&self.values, key, value)
    }
    fn login(&self, account: &AccountKey) -> StoredLogin {
        locked(&self.logins)
            .get(&account.id())
            .cloned()
            .unwrap_or(StoredLogin::Absent)
    }
    fn renew(&self, account: &AccountKey, next: AccountCredentials) -> bool {
        let mut logins = locked(&self.logins);
        let Some(StoredLogin::Login(held)) = logins.get_mut(&account.id()) else {
            return false;
        };
        if !held.accepts_renewal(&next) {
            return false;
        }
        *held = next;
        true
    }
}
#[derive(Default)]
pub struct Notifications(Mutex<Vec<String>>);
impl Notifier for Notifications {
    fn notify(&self, event: &str) {
        locked(&self.0).push(event.into())
    }
}
impl Notifications {
    pub fn events(&self) -> Vec<String> {
        locked(&self.0).clone()
    }
}

#[derive(Default)]
pub struct MemoryStorage(Mutex<BTreeMap<String, Vec<u8>>>);
impl Storage for MemoryStorage {
    fn load(&self, name: &str) -> Option<Vec<u8>> {
        locked(&self.0).get(name).cloned()
    }
    fn save(&self, name: &str, bytes: Option<Vec<u8>>) -> bool {
        update(&self.0, name, bytes);
        true
    }
}

pub fn offline(home: PathBuf, now: Instant) -> Env {
    Env {
        runtime: Arc::default(),
        trace_id: || "00000000-0000-4000-8000-000000000001".into(),
        os_name: "macOS",
        os_version: "15.4.1".into(),
        app_version: "0".into(),
        paths: Arc::new(FixedPaths {
            data: home.join(".pulse"),
            home,
            configs: Default::default(),
        }),
        clock: Arc::new(FixedClock::new(now)),
        http: Arc::new(ReplayHttp::default()),
        files: Arc::new(MemoryFiles::default()),
        processes: Arc::new(ReplayProcesses::default()),
        memo: Arc::new(MemoryMemo::default()),
        secrets: Arc::new(MemoryStore::default()),
        notifier: Arc::new(Notifications::default()),
        storage: Arc::new(MemoryStorage::default()),
    }
}

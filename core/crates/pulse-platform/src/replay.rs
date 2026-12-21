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
pub struct FixedClock(Mutex<Instant>);
impl FixedClock {
    pub fn new(now: Instant) -> Self {
        Self(Mutex::new(now))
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
    fn local_day(&self, at: Instant) -> chrono::NaiveDate {
        at.date_naive()
    }
    async fn sleep(&self, delay: Duration) {
        if let Ok(d) = TimeDelta::from_std(delay) {
            self.advance(d);
        }
    }
}
#[derive(Default)]
pub struct MemoryFiles(pub BTreeMap<PathBuf, (Vec<u8>, Instant)>);
impl Files for MemoryFiles {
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
pub struct Invocation {
    pub command: Command,
    pub result: Result<Output, ProcessError>,
    pub duration: Duration,
}
#[derive(Default)]
struct ProcessTape {
    pending: VecDeque<Invocation>,
    actual: Vec<Command>,
    failed: bool,
}
#[derive(Default)]
pub struct ReplayProcesses(Mutex<ProcessTape>);
impl ReplayProcesses {
    pub fn matches_so_far(&self, commands: &[Command]) -> bool {
        let t = locked(&self.0);
        !t.failed && t.actual == commands
    }
    pub fn new(script: Vec<Invocation>) -> Self {
        Self(Mutex::new(ProcessTape {
            pending: script.into(),
            ..ProcessTape::default()
        }))
    }
    pub fn finish(&self) -> Result<Vec<Command>, Difference> {
        let t = locked(&self.0);
        if t.failed {
            return Err(Difference::Command);
        }
        if !t.pending.is_empty() {
            return Err(Difference::MissingCommand);
        }
        Ok(t.actual.clone())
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
        if i.duration > timeout {
            Err(ProcessError::TimedOut)
        } else {
            i.result
        }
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
pub struct MemoryStore(Mutex<BTreeMap<String, Vec<u8>>>);
impl SecretStore for MemoryStore {
    fn get(&self, key: &str) -> Option<Vec<u8>> {
        locked(&self.0).get(key).cloned()
    }
    fn set(&self, key: &str, value: Option<Vec<u8>>) {
        update(&self.0, key, value)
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

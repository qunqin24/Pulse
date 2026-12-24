//! Says that a newer Pulse for Windows exists. The installer is not signed, so
//! Pulse never downloads or runs anything: it only asks GitHub which releases
//! there are, and offers to open the release's page in the browser.
use crate::backend::Read;
use pulse_model::Instant;
use pulse_platform::{Env, Request, Storage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    cmp::Ordering,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::sync::Notify;

/// The version of this build. A preview's build sets the variable to the whole
/// version its installer is named after.
pub const VERSION: &str = match option_env!("PULSE_WINDOWS_VERSION") {
    Some(version) => version,
    None => include_str!("../../../../VERSION").trim_ascii(),
};

const RELEASES: &str = "https://api.github.com/repos/qunqin24/Pulse/releases?per_page=20";
/// The only addresses ever opened start like this.
const PAGES: &str = "https://github.com/qunqin24/Pulse/releases/tag/";
/// Far above twenty releases with their notes.
const BODY_CEILING: usize = 2 * 1024 * 1024;
const FILE: &str = "updates.json";
/// Seconds after the start before the first check, and between two checks.
const FIRST: i64 = 60;
const DAY: i64 = 24 * 60 * 60;

/// A version such as `1.10.0` or `1.10.0-preview.2`.
#[derive(PartialEq, Eq)]
struct Version {
    numbers: [u64; 4],
    /// Empty for a final release.
    preview: Vec<Part>,
}

/// Declared in this order so that a number sorts before a word.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Number(u64),
    Word(String),
}

impl Version {
    fn parse(text: &str) -> Option<Self> {
        if text.len() > 64 {
            return None;
        }
        // Build metadata does not order versions.
        let text = text.split_once('+').map_or(text, |(version, _)| version);
        let (release, preview) = match text.split_once('-') {
            Some((release, preview)) => (release, Some(preview)),
            None => (text, None),
        };
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let mut numbers = [0; 4];
        let parts: Vec<&str> = release.split('.').collect();
        if parts.len() > numbers.len() {
            return None;
        }
        for (number, part) in numbers.iter_mut().zip(parts) {
            *number = digits(part).then(|| part.parse().ok())??;
        }
        let preview = match preview {
            None => Vec::new(),
            Some(preview) => preview
                .split('.')
                .map(|part| {
                    if digits(part) {
                        part.parse().ok().map(Part::Number)
                    } else {
                        let word = part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
                        (word && !part.is_empty()).then(|| Part::Word(part.to_owned()))
                    }
                })
                .collect::<Option<_>>()?,
        };
        Some(Self { numbers, preview })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.numbers.cmp(&other.numbers).then_with(|| {
            // A preview comes before its final release.
            match (self.preview.is_empty(), other.preview.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.preview.cmp(&other.preview),
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A release with a Windows installer.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    /// Its page, always under `PAGES`.
    pub page: String,
}

impl Release {
    /// Whether it may be offered: newer than this build, with a page that is
    /// safe to open. Also asked of what was saved, which may be out of date.
    fn offered(&self, current: &str) -> bool {
        let newer = matches!(
            (Version::parse(&self.version), Version::parse(current)),
            (Some(found), Some(current)) if found > current
        );
        newer && is_page(&self.page)
    }
}

fn is_page(address: &str) -> bool {
    address.strip_prefix(PAGES).is_some_and(|tag| {
        !tag.is_empty()
            && !tag.starts_with('.')
            && tag
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
    })
}

/// No answer: not reached, refused, or not what was asked for.
pub struct Unanswered;

/// The newest release newer than `current` that has a Windows installer. None
/// when this build is up to date.
fn newest(body: &[u8], current: &str) -> Result<Option<Release>, Unanswered> {
    if body.len() > BODY_CEILING {
        return Err(Unanswered);
    }
    let releases: Vec<Value> = serde_json::from_slice(body).map_err(|_| Unanswered)?;
    Ok(releases
        .iter()
        .filter(|release| release["draft"] == false)
        .filter_map(|release| {
            let page = release["html_url"].as_str()?;
            release["assets"]
                .as_array()?
                .iter()
                .filter_map(|asset| {
                    let version = asset["name"]
                        .as_str()?
                        .strip_prefix("Pulse-Windows-")?
                        .strip_suffix("-x64-Setup.exe")?;
                    let found = Release {
                        version: version.to_owned(),
                        page: page.to_owned(),
                    };
                    found.offered(current).then_some(found)
                })
                .next()
        })
        .max_by_key(|release| Version::parse(&release.version)))
}

/// Asks GitHub. The request carries nothing about the user, and goes through
/// `env.http`, so the proxy chosen in Settings applies.
pub async fn ask(env: &Env, current: &str) -> Result<Option<Release>, Unanswered> {
    let mut request = Request::get(RELEASES);
    request.timeout = Duration::from_secs(30);
    request.headers.insert("User-Agent".into(), "Pulse".into());
    request
        .headers
        .insert("Accept".into(), "application/vnd.github+json".into());
    let reply = env.http.send(request).await.map_err(|_| Unanswered)?;
    if reply.status != 200 {
        return Err(Unanswered);
    }
    newest(&reply.body, current)
}

/// Kept in Pulse's storage, so that a restart does not ask again.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Saved {
    /// Seconds since 1970 when the last check began.
    checked_at: Option<i64>,
    /// GitHub has answered at least once, so "up to date" can be said.
    answered: bool,
    found: Option<Release>,
    /// The version a notification has been posted for.
    told: Option<String>,
}

/// What the About page shows.
#[derive(Clone, Default)]
pub struct UpdateView {
    pub checking: bool,
    /// A check the user asked for got no answer.
    pub failed: bool,
    pub answered: bool,
    pub newer: Option<Release>,
}

type Answer = Result<Option<Release>, Unanswered>;
/// Starts asking for a release newer than the version given.
pub type Ask<'a> = &'a dyn Fn(&'static str) -> Read<Answer>;

pub struct Updates {
    saved: Saved,
    current: &'static str,
    started: Instant,
    checking: bool,
    /// The user asked for the check under way.
    asked: bool,
    failed: bool,
    answer: Arc<Mutex<Option<Answer>>>,
}

impl Updates {
    pub fn load(storage: &dyn Storage, now: Instant, current: &'static str) -> Self {
        let mut saved: Saved = storage
            .load(FILE)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        // Since it was saved, this build may have caught up.
        saved.found = saved.found.filter(|found| found.offered(current));
        Self {
            saved,
            current,
            started: now,
            checking: false,
            asked: false,
            failed: false,
            answer: Arc::default(),
        }
    }

    pub fn view(&self) -> UpdateView {
        UpdateView {
            checking: self.checking,
            failed: self.failed,
            answered: self.saved.answered,
            newer: self.saved.found.clone(),
        }
    }

    fn save(&self, storage: &dyn Storage) {
        if let Ok(bytes) = serde_json::to_vec(&self.saved) {
            storage.save(FILE, Some(bytes));
        }
    }

    /// Whether to check by itself now. A time that lies ahead means the clock
    /// was set back, and counts as long ago.
    fn due(&self, now: Instant) -> bool {
        let started = (now - self.started).num_seconds();
        if self.checking || (0..FIRST).contains(&started) {
            return false;
        }
        self.saved
            .checked_at
            .is_none_or(|at| !(0..DAY).contains(&now.timestamp().saturating_sub(at)))
    }

    fn begin(
        &mut self,
        storage: &dyn Storage,
        ask: Ask,
        done: &Arc<Notify>,
        now: Instant,
        asked: bool,
    ) {
        // A check already under way answers the button too.
        self.asked |= asked;
        self.failed = false;
        if self.checking {
            return;
        }
        self.checking = true;
        self.saved.checked_at = Some(now.timestamp());
        self.save(storage);
        let read = tokio::spawn(ask(self.current));
        let (answer, done) = (self.answer.clone(), done.clone());
        tokio::spawn(async move {
            // A check that broke must not leave the button waiting.
            let found = read.await.unwrap_or(Err(Unanswered));
            *answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
            done.notify_one();
        });
    }

    /// The "Check now" button.
    pub fn check_now(&mut self, storage: &dyn Storage, ask: Ask, done: &Arc<Notify>, now: Instant) {
        self.begin(storage, ask, done, now, true);
    }

    /// Takes in an answer, and starts the daily check when it is time. Gives
    /// back a version to tell about, once for each. With automatic checks off
    /// nothing is asked and nothing is told.
    pub fn turn(
        &mut self,
        storage: &dyn Storage,
        ask: Ask,
        done: &Arc<Notify>,
        now: Instant,
        automatic: bool,
    ) -> Option<String> {
        let answer = self
            .answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let mut asked = false;
        if let Some(answer) = answer {
            self.checking = false;
            asked = std::mem::take(&mut self.asked);
            match answer {
                Ok(found) => {
                    self.saved.answered = true;
                    self.saved.found = found.filter(|found| found.offered(self.current));
                    self.save(storage);
                }
                // An automatic check that fails says nothing.
                Err(Unanswered) => self.failed = asked,
            }
        }
        if automatic && self.due(now) {
            self.begin(storage, ask, done, now, false);
        }
        let version = self.saved.found.as_ref()?.version.clone();
        if self.saved.told.as_ref() == Some(&version) || !(automatic || asked) {
            return None;
        }
        self.saved.told = Some(version.clone());
        self.save(storage);
        // Whoever pressed the button is looking at the answer.
        (!asked).then_some(version)
    }
}

/// What `--demo` shows, so that the row can be looked at without the network.
pub fn sample() -> Release {
    let major = Version::parse(VERSION).map_or(1, |version| version.numbers[0]);
    let version = format!("{}.0.0", major.saturating_add(1));
    Release {
        page: format!("{PAGES}v{version}"),
        version,
    }
}

/// Saved as though already checked and told, so `--demo` posts no balloon.
pub fn keep_sample(storage: &dyn Storage, now: Instant) {
    let release = sample();
    let saved = Saved {
        checked_at: Some(now.timestamp()),
        answered: true,
        told: Some(release.version.clone()),
        found: Some(release),
    };
    if let Ok(bytes) = serde_json::to_vec(&saved) {
        storage.save(FILE, Some(bytes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use chrono::TimeDelta;
    use pulse_model::Unavailability;
    use pulse_platform::{
        Http, Response,
        replay::{MemoryStorage, offline},
    };
    use std::sync::atomic::{AtomicUsize, Ordering as Count};
    use tokio::sync::Semaphore;

    fn at(seconds: i64) -> Instant {
        Instant::UNIX_EPOCH + TimeDelta::seconds(1_800_000_000 + seconds)
    }

    fn release(tag: &str, draft: bool, assets: &[&str]) -> Value {
        let assets: Vec<Value> = assets
            .iter()
            .map(|name| serde_json::json!({ "name": name }))
            .collect();
        serde_json::json!({
            "tag_name": tag, "draft": draft, "prerelease": tag.contains('-'),
            "html_url": format!("{PAGES}{tag}"), "assets": assets,
        })
    }

    fn windows(version: &str) -> Value {
        let file = format!("Pulse-Windows-{version}-x64-Setup.exe");
        release(&format!("v{version}"), false, &[&file])
    }

    fn found(releases: &[Value], current: &str) -> Option<String> {
        let body = serde_json::to_vec(releases).unwrap();
        newest(&body, current).ok().unwrap().map(|r| r.version)
    }

    #[test]
    fn versions_are_compared_number_by_number() {
        let order = [
            "1.9.0",
            "1.9.1",
            "1.10.0-alpha",
            "1.10.0-preview.2",
            "1.10.0-preview.10",
            "1.10.0-preview.10.1",
            "1.10.0",
            "1.10.0.1",
            "2.0.0",
        ];
        for pair in order.windows(2) {
            let [low, high] = [pair[0], pair[1]].map(|v| Version::parse(v).unwrap());
            assert!(low < high, "{pair:?}");
        }
        assert!(Version::parse("1.2") == Version::parse("1.2.0+build.7"));
        for bad in [
            "",
            "v1",
            "1.x",
            "1..0",
            "1.0.0-",
            "1.0-a..b",
            "1.2.3.4.5",
            "-1",
            "1 .0",
        ] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
        assert!(Version::parse(&"9".repeat(40)).is_none());
        assert!(Version::parse(VERSION).is_some());
    }

    #[test]
    fn only_a_newer_release_with_a_windows_installer_counts() {
        let mac = release("v1.30.0", false, &["Pulse-1.30.0.dmg", "Pulse-1.30.0.zip"]);
        assert_eq!(found(std::slice::from_ref(&mac), "1.22.0"), None);
        let near = release(
            "v1.29.0",
            false,
            &[
                "Pulse-Windows-1.29.0-arm64-Setup.exe",
                "Pulse-Windows-1.29.0-x64-Setup.exe.sig",
                "pulse-windows-1.29.0-x64-setup.exe",
            ],
        );
        let draft = release("v1.28.0", true, &["Pulse-Windows-1.28.0-x64-Setup.exe"]);
        let all = [
            mac,
            near,
            draft,
            windows("1.23.0"),
            windows("1.23.1-preview.1"),
        ];
        assert_eq!(found(&all, "1.22.0").as_deref(), Some("1.23.1-preview.1"));
        assert_eq!(found(&all, "1.23.1-preview.1"), None);
        assert_eq!(found(&all, "1.23.1"), None);
        assert_eq!(found(&all, "2.0.0"), None);
    }

    #[test]
    fn no_address_outside_the_repository_is_opened() {
        for address in [
            "http://github.com/qunqin24/Pulse/releases/tag/v9.0.0",
            "https://github.com.example/qunqin24/Pulse/releases/tag/v9.0.0",
            "https://github.com@example.com/qunqin24/Pulse/releases/tag/v9.0.0",
            "https://github.com/someone/Pulse/releases/tag/v9.0.0",
            "https://github.com/qunqin24/Pulse/releases/tag/../../../../evil/repo",
            "https://github.com/qunqin24/Pulse/releases/tag/..",
            "https://github.com/qunqin24/Pulse/releases/tag/%2e%2e",
            "https://github.com/qunqin24/Pulse/releases/tag/v9?to=x",
            "https://github.com/qunqin24/Pulse/releases/tag/",
            "file:///C:/Windows/System32/calc.exe",
        ] {
            let mut hostile = windows("9.0.0");
            hostile["html_url"] = address.into();
            assert_eq!(found(&[hostile], "1.0.0"), None, "{address}");
        }
    }

    #[test]
    fn a_broken_or_huge_reply_is_no_answer() {
        for body in ["", "not json", "{\"message\":\"rate limited\"}", "[1,"] {
            assert!(newest(body.as_bytes(), "1.0.0").is_err(), "{body}");
        }
        let huge = format!("[{}]", " ".repeat(BODY_CEILING));
        assert!(newest(huge.as_bytes(), "1.0.0").is_err());
        let odd = r#"[null, 3, {"draft": false}, {"draft": false, "html_url": 1, "assets": {}},
            {"assets": [{"name": "Pulse-Windows-9.0.0-x64-Setup.exe"}]}]"#;
        assert!(matches!(newest(odd.as_bytes(), "1.0.0"), Ok(None)));
    }

    struct Server {
        status: u16,
        body: Vec<u8>,
        asked: Mutex<Vec<Request>>,
    }

    #[async_trait]
    impl Http for Server {
        async fn send(&self, request: Request) -> Result<Response, Unavailability> {
            self.asked.lock().unwrap().push(request);
            Ok(Response {
                status: self.status,
                headers: Default::default(),
                body: self.body.clone(),
            })
        }
    }

    #[tokio::test]
    async fn the_request_says_nothing_about_the_user() {
        for status in [200, 301, 403, 500] {
            let server = Arc::new(Server {
                status,
                body: serde_json::to_vec(&[windows("9.0.0")]).unwrap(),
                asked: Mutex::default(),
            });
            let mut env = offline("/nobody".into(), at(0));
            env.http = server.clone();
            assert_eq!(ask(&env, "1.0.0").await.is_ok(), status == 200);
            let asked = server.asked.lock().unwrap();
            assert_eq!(asked.len(), 1);
            assert_eq!(
                (asked[0].method.as_str(), asked[0].url.as_str()),
                ("GET", RELEASES)
            );
            assert!(asked[0].body.is_none());
            let names: Vec<&str> = asked[0].headers.keys().map(String::as_str).collect();
            assert_eq!(names, ["Accept", "User-Agent"]);
            assert_eq!(asked[0].header("user-agent"), Some("Pulse"));
        }
    }

    /// The service's side of a check: a server that answers when allowed to.
    struct Desk {
        storage: MemoryStorage,
        done: Arc<Notify>,
        gate: Arc<Semaphore>,
        asked: AtomicUsize,
        /// None when the server can't be reached.
        version: Mutex<Option<&'static str>>,
    }

    impl Desk {
        fn new(version: Option<&'static str>) -> Self {
            Self {
                storage: MemoryStorage::default(),
                done: Arc::default(),
                gate: Arc::new(Semaphore::new(100)),
                asked: AtomicUsize::new(0),
                version: Mutex::new(version),
            }
        }
        fn open(&self, now: i64) -> Updates {
            Updates::load(&self.storage, at(now), "1.0.0")
        }
        fn answer(&self, current: &'static str) -> Read<Answer> {
            self.asked.fetch_add(1, Count::SeqCst);
            let version = *self.version.lock().unwrap();
            let gate = self.gate.clone();
            Box::pin(async move {
                let _through = gate.acquire().await;
                let version = version.ok_or(Unanswered)?;
                newest(&serde_json::to_vec(&[windows(version)]).unwrap(), current)
            })
        }
        fn turn(&self, updates: &mut Updates, now: i64, automatic: bool) -> Option<String> {
            let ask = |current| self.answer(current);
            updates.turn(&self.storage, &ask, &self.done, at(now), automatic)
        }
        fn press(&self, updates: &mut Updates, now: i64) {
            let ask = |current| self.answer(current);
            updates.check_now(&self.storage, &ask, &self.done, at(now));
        }
        /// Waits for the answer and takes it in.
        async fn answered(
            &self,
            updates: &mut Updates,
            now: i64,
            automatic: bool,
        ) -> Option<String> {
            self.done.notified().await;
            self.turn(updates, now, automatic)
        }
        fn asked(&self) -> usize {
            self.asked.load(Count::SeqCst)
        }
    }

    #[tokio::test]
    async fn once_a_day_across_restarts_and_a_clock_set_back() {
        let desk = Desk::new(Some("1.0.0"));
        let mut updates = desk.open(0);
        desk.turn(&mut updates, 0, true);
        desk.turn(&mut updates, FIRST - 1, true);
        assert_eq!(desk.asked(), 0);
        desk.turn(&mut updates, FIRST, true);
        assert_eq!(desk.answered(&mut updates, FIRST, true).await, None);
        assert_eq!(desk.asked(), 1);
        assert!(updates.view().answered && updates.view().newer.is_none());

        let mut again = desk.open(1000);
        desk.turn(&mut again, 1000 + FIRST, true);
        desk.turn(&mut again, FIRST + DAY - 1, true);
        assert_eq!(desk.asked(), 1);
        desk.turn(&mut again, FIRST + DAY, true);
        desk.answered(&mut again, FIRST + DAY, true).await;
        assert_eq!(desk.asked(), 2);

        // The last check now lies ahead of the clock.
        let mut back = desk.open(-5 * DAY);
        desk.turn(&mut back, -5 * DAY + FIRST, true);
        desk.answered(&mut back, -5 * DAY + FIRST, true).await;
        desk.turn(&mut back, -5 * DAY + 2 * FIRST, true);
        assert_eq!(desk.asked(), 3);
    }

    #[tokio::test]
    async fn one_notification_for_each_version() {
        let desk = Desk::new(Some("1.1.0"));
        let mut updates = desk.open(0);
        desk.turn(&mut updates, FIRST, true);
        let told = desk.answered(&mut updates, FIRST, true).await;
        assert_eq!(told.as_deref(), Some("1.1.0"));
        assert_eq!(desk.turn(&mut updates, FIRST + 1, true), None);

        let mut again = desk.open(DAY);
        assert!(again.view().newer.is_some());
        desk.turn(&mut again, 2 * DAY, true);
        assert_eq!(desk.answered(&mut again, 2 * DAY, true).await, None);

        *desk.version.lock().unwrap() = Some("1.2.0");
        desk.turn(&mut again, 4 * DAY, true);
        let told = desk.answered(&mut again, 4 * DAY, true).await;
        assert_eq!(told.as_deref(), Some("1.2.0"));

        // Installed since: nothing is offered from what was saved.
        let updates = Updates::load(&desk.storage, at(5 * DAY), "1.2.0");
        assert!(updates.view().newer.is_none());
    }

    #[tokio::test]
    async fn switched_off_nothing_is_asked_or_told() {
        let desk = Desk::new(Some("1.1.0"));
        let mut updates = desk.open(0);
        for now in [FIRST, DAY, 9 * DAY] {
            assert_eq!(desk.turn(&mut updates, now, false), None);
        }
        assert_eq!(desk.asked(), 0);
        // The button still asks, and posts no notification.
        desk.press(&mut updates, 9 * DAY);
        assert_eq!(desk.answered(&mut updates, 9 * DAY, false).await, None);
        assert_eq!(desk.asked(), 1);
        assert!(updates.view().newer.is_some());
    }

    #[tokio::test]
    async fn switched_off_while_asking_is_not_told() {
        let desk = Desk::new(Some("1.1.0"));
        let mut updates = desk.open(0);
        desk.turn(&mut updates, FIRST, true);
        assert_eq!(desk.answered(&mut updates, FIRST, false).await, None);
        // Still to be told once checks are on again.
        let told = desk.turn(&mut updates, FIRST + 1, true);
        assert_eq!(told.as_deref(), Some("1.1.0"));
    }

    #[tokio::test]
    async fn the_button_waits_for_its_check_and_says_when_it_failed() {
        let desk = Desk::new(None);
        let mut updates = desk.open(0);
        desk.turn(&mut updates, FIRST, true);
        desk.answered(&mut updates, FIRST, true).await;
        let view = updates.view();
        assert!(
            !view.failed && !view.answered,
            "an automatic check says nothing"
        );

        desk.gate.forget_permits(100);
        desk.press(&mut updates, FIRST + 1);
        desk.press(&mut updates, FIRST + 2);
        desk.turn(&mut updates, FIRST + 3 * DAY, true);
        assert_eq!(desk.asked(), 2);
        assert!(updates.view().checking);
        desk.gate.add_permits(1);
        desk.answered(&mut updates, FIRST + 3, false).await;
        assert!(updates.view().failed && !updates.view().checking);
    }

    #[test]
    fn a_damaged_file_starts_afresh() {
        let desk = Desk::new(None);
        for bytes in [
            "{".to_owned(),
            r#"{"found":{"version":"9.0.0","page":"https://example.com/"}}"#.to_owned(),
        ] {
            desk.storage.save(FILE, Some(bytes.into_bytes()));
            assert!(desk.open(0).view().newer.is_none());
        }
    }
}

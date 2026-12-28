//! Says that a newer Pulse for Windows exists, and fetches it when asked. By
//! itself it only checks, until "Install automatically" is on: a scheduled
//! check then downloads too, and the version is installed once the windows
//! say Pulse is idle (`update_install`). A portable copy is offered the
//! release's page.
use crate::{
    backend::Read,
    update_install::{self, Failure, PageOnly, Updater},
};
use pulse_model::Instant;
use pulse_platform::{Env, Request, Storage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    cmp::Ordering,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::{sync::Notify, task::AbortHandle};

/// The version of this build. A preview's build sets the variable to the whole
/// version its installer is named after.
pub const VERSION: &str = match option_env!("PULSE_WINDOWS_VERSION") {
    Some(version) => version,
    None => include_str!("../../../../VERSION").trim_ascii(),
};

const RELEASES: &str = "https://api.github.com/repos/qunqin24/Pulse/releases?per_page=20";
/// The only addresses ever opened start like this.
const PAGES: &str = "https://github.com/qunqin24/Pulse/releases/tag/";
/// What is kept of a release's notes, in characters.
const NOTES_LONGEST: usize = 4000;
/// An installer that has not ended Pulse by now did not get far.
const INSTALLING: i64 = 2 * 60;
/// Far above twenty releases with their notes.
const BODY_CEILING: usize = 2 * 1024 * 1024;
pub const FILE: &str = "updates.json";
/// Seconds after the start before the first check.
const FIRST: i64 = 60;
const HOUR: i64 = 60 * 60;
/// The hours between two scheduled checks to choose from, as the Mac's
/// `AppUpdate.CheckInterval`, and the one used until one is chosen.
pub const EVERY: [u32; 7] = [1, 2, 6, 12, 24, 72, 168];
const USUAL: u32 = 2;

/// The nearest choice, for a figure set some other way.
pub fn hours(saved: Option<u32>) -> u32 {
    let saved = saved.unwrap_or(USUAL);
    EVERY
        .into_iter()
        .min_by_key(|choice| choice.abs_diff(saved))
        .unwrap_or(USUAL)
}

/// What the user lets Pulse do by itself.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// Ask on a schedule at all.
    pub checks: bool,
    /// Download and install what a scheduled check finds.
    pub installs: bool,
    /// Hours between two scheduled checks.
    pub every: u32,
}

/// A version such as `1.10.0` or `1.10.0-preview.2`.
#[derive(PartialEq, Eq)]
pub(crate) struct Version {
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
    pub(crate) fn parse(text: &str) -> Option<Self> {
        // It becomes part of a file name.
        if !plain(text) {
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

impl Version {
    /// Newer than `current`, and not a preview for somebody who has a final
    /// release, as in the Mac's feed.
    pub(crate) fn follows(&self, current: &Self) -> bool {
        self > current && (self.preview.is_empty() || !current.preview.is_empty())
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

/// Nothing that could step out of a folder or an address.
fn plain(text: &str) -> bool {
    text.len() <= 64
        && !text.is_empty()
        && !text.starts_with('.')
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

/// The installer's name in a release.
pub fn setup_name(version: &str) -> String {
    format!("Pulse-Windows-{version}-x64-Setup.exe")
}

/// What an update is made of. Absent from a release without a signature.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Files {
    pub setup: String,
    pub signature: String,
    pub size: u64,
}

impl Files {
    fn sound(&self, version: &str) -> bool {
        let tag = self
            .setup
            .strip_prefix(update_install::DOWNLOADS)
            .and_then(|rest| rest.strip_suffix(&setup_name(version)))
            .and_then(|rest| rest.strip_suffix('/'));
        tag.is_some_and(plain)
            && self.signature == format!("{}.ed25519", self.setup)
            && (1..=update_install::LARGEST).contains(&self.size)
    }
}

/// What the release says it brought, as plain text.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    pub chinese: String,
    pub english: String,
}

/// A release with a Windows installer.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    /// Its page, always under `PAGES`.
    pub page: String,
    #[serde(default)]
    pub files: Option<Files>,
    #[serde(default)]
    pub notes: Notes,
}

impl Release {
    /// Whether it may be offered: newer than this build, with a page that is
    /// safe to open. Also asked of what was saved, which may be out of date.
    fn offered(&self, current: &str) -> bool {
        let newer = matches!(
            (Version::parse(&self.version), Version::parse(current)),
            (Some(found), Some(current)) if found.follows(&current)
        );
        newer && is_page(&self.page)
    }

    /// Without files that are not where this repository's releases are.
    fn tidied(mut self) -> Self {
        self.files = self.files.filter(|files| files.sound(&self.version));
        self
    }
}

fn is_page(address: &str) -> bool {
    address.strip_prefix(PAGES).is_some_and(plain)
}

/// The changelog's language sections of a release page, or all of a page that
/// is not written that way. The installation help and the line about upgrading
/// are the Mac's, and are left out.
fn notes(body: &str) -> Notes {
    let section = |id: &str| {
        let start = format!("<h2 id=\"{id}-pulse-");
        let mut lines = body.lines().skip_while(|line| !line.starts_with(&start));
        lines.next()?;
        Some(said(lines.take_while(|line| {
            let line = line.trim();
            !(line == "---"
                || line.starts_with("<h2 ")
                || line == "## 安装"
                || line == "## Install")
        })))
    };
    let all = || said(body.lines());
    Notes {
        chinese: section("cn").unwrap_or_else(all),
        english: section("en").unwrap_or_else(all),
    }
}

/// Markdown as plain text: headings and bullets kept as lines, marks and link
/// addresses dropped.
fn said<'a>(lines: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    let mut gap = false;
    for line in lines {
        let line = line.trim();
        if line.starts_with('<')
            || line.starts_with("**已经在运行")
            || line.starts_with("**Already running")
        {
            continue;
        }
        if line.is_empty() {
            gap = !out.is_empty();
            continue;
        }
        let line = line.trim_start_matches('#').trim_start();
        let (bullet, line) = match line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            Some(rest) => ("• ", rest),
            None => ("", line),
        };
        if !out.is_empty() {
            out.push('\n');
        }
        if std::mem::take(&mut gap) {
            out.push('\n');
        }
        out.push_str(bullet);
        out.push_str(&unlinked(line).replace("**", "").replace('`', ""));
    }
    match out.char_indices().nth(NOTES_LONGEST) {
        Some((at, _)) => format!("{}…", out.get(..at).unwrap_or_default()),
        None => out,
    }
}

/// `[words](address)` as its words.
fn unlinked(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find('[') {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let link = from.get(1..).and_then(|from| {
            let (words, after) = from.split_once("](")?;
            let (_, after) = after.split_once(')')?;
            (!words.contains('[')).then_some((words, after))
        });
        match link {
            Some((words, after)) => {
                out.push_str(words);
                rest = after;
            }
            None => {
                out.push('[');
                rest = from.get(1..).unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
    out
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
            let assets = release["assets"].as_array()?;
            assets
                .iter()
                .filter_map(|asset| {
                    let name = asset["name"].as_str()?;
                    let version = name
                        .strip_prefix("Pulse-Windows-")?
                        .strip_suffix("-x64-Setup.exe")?;
                    let signed = format!("{name}.ed25519");
                    let signature = assets.iter().find(|asset| asset["name"] == *signed);
                    let files = signature.and_then(|signature| {
                        Some(Files {
                            setup: asset["browser_download_url"].as_str()?.to_owned(),
                            signature: signature["browser_download_url"].as_str()?.to_owned(),
                            size: asset["size"].as_u64()?,
                        })
                    });
                    let found = Release {
                        version: version.to_owned(),
                        page: page.to_owned(),
                        files,
                        notes: notes(release["body"].as_str().unwrap_or_default()),
                    };
                    found.offered(current).then(|| found.tidied())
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
    /// The version Pulse has started to install by itself. It does so once:
    /// an installer that fails must not restart Pulse over and over.
    tried: Option<String>,
}

/// What the About page shows.
#[derive(Clone, Default)]
pub struct UpdateView {
    pub checking: bool,
    /// A check the user asked for got no answer.
    pub failed: bool,
    pub answered: bool,
    pub newer: Option<Release>,
    /// Pulse can download and install `newer` itself.
    pub installs: bool,
    /// This copy can be updated, and so can what is newer, if anything is.
    pub offers_automatic: bool,
    /// The downloaded version is installed once Pulse is idle.
    pub waits: bool,
    pub stage: Stage,
}

/// How far the newer version has come.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Offered,
    /// Percent.
    Downloading(u8),
    Ready,
    Installing,
    Failed(Failure),
}

/// What a download says while the loop is elsewhere.
#[derive(Default)]
struct Heard {
    percent: u8,
    done: Option<Result<(), Failure>>,
}

struct Job {
    abort: AbortHandle,
    heard: Arc<Mutex<Heard>>,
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
    updater: Arc<dyn Updater>,
    stage: Stage,
    job: Option<Job>,
    installing_since: Option<Instant>,
    /// As of the last turn. None before the first.
    plan: Option<Plan>,
}

impl Updates {
    pub fn load(storage: &dyn Storage, now: Instant, current: &'static str) -> Self {
        let mut saved: Saved = storage
            .load(FILE)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        // Since it was saved, this build may have caught up.
        saved.found = saved
            .found
            .filter(|found| found.offered(current))
            .map(Release::tidied);
        Self {
            saved,
            current,
            started: now,
            checking: false,
            asked: false,
            failed: false,
            answer: Arc::default(),
            updater: Arc::new(PageOnly),
            stage: Stage::Offered,
            job: None,
            installing_since: None,
            plan: None,
        }
    }

    /// Gives the means to install, and clears what an earlier run left.
    pub fn over(mut self, updater: Arc<dyn Updater>) -> Self {
        updater.sweep();
        self.updater = updater;
        self
    }

    pub fn view(&self) -> UpdateView {
        UpdateView {
            checking: self.checking,
            failed: self.failed,
            answered: self.saved.answered,
            installs: self.updater.installs()
                && self
                    .saved
                    .found
                    .as_ref()
                    .is_some_and(|found| found.files.is_some()),
            offers_automatic: self.updater.installs()
                && self
                    .saved
                    .found
                    .as_ref()
                    .is_none_or(|found| found.files.is_some()),
            waits: self.waits(),
            newer: self.saved.found.clone(),
            stage: self.stage,
        }
    }

    fn files(&self) -> Option<(String, Files)> {
        let found = self.saved.found.as_ref()?;
        Some((found.version.clone(), found.files.clone()?))
    }

    /// Whether Pulse may download and install by itself. Not without
    /// scheduled checks, which hide the switch.
    fn by_itself(&self) -> bool {
        self.updater.automatic() && self.plan.is_some_and(|plan| plan.checks && plan.installs)
    }

    /// The newer version, unless Pulse has already tried to install it.
    fn untried(&self) -> bool {
        self.saved
            .found
            .as_ref()
            .is_some_and(|found| self.saved.tried.as_ref() != Some(&found.version))
    }

    fn waits(&self) -> bool {
        self.stage == Stage::Ready && self.by_itself() && self.untried()
    }

    /// The windows say that Pulse is idle: nothing of it would be cut off.
    pub fn install_when_idle(&mut self, storage: &dyn Storage, done: &Arc<Notify>, now: Instant) {
        if !self.waits() {
            return;
        }
        self.saved.tried = self.saved.found.as_ref().map(|found| found.version.clone());
        self.save(storage);
        self.act("install", done, now);
    }

    /// What a scheduled check found, fetched without being asked.
    fn fetch_by_itself(&mut self, done: &Arc<Notify>, now: Instant) {
        if self.by_itself()
            && self.untried()
            && matches!(self.stage, Stage::Offered | Stage::Failed(_))
        {
            self.act("download", done, now);
        }
    }

    /// The button under the newer version, and what "Install automatically"
    /// does in its place. Nothing else starts a download or an installer.
    pub fn act(&mut self, action: &str, done: &Arc<Notify>, now: Instant) {
        if !self.updater.installs() {
            return;
        }
        let Some((version, files)) = self.files() else {
            return;
        };
        match (action, self.stage) {
            ("download", Stage::Offered | Stage::Failed(_)) => {
                let heard = Arc::<Mutex<Heard>>::default();
                let (told, wake) = (heard.clone(), done.clone());
                let progress = Box::new(move |percent| {
                    told.lock().unwrap_or_else(PoisonError::into_inner).percent = percent;
                    wake.notify_one();
                });
                let task = tokio::spawn(self.updater.clone().download(version, files, progress));
                let abort = task.abort_handle();
                let (told, wake) = (heard.clone(), done.clone());
                tokio::spawn(async move {
                    let result = task.await.unwrap_or(Err(Failure::Network));
                    told.lock().unwrap_or_else(PoisonError::into_inner).done = Some(result);
                    wake.notify_one();
                });
                self.job = Some(Job { abort, heard });
                self.stage = Stage::Downloading(0);
            }
            ("cancel", Stage::Downloading(_)) => self.drop_download(),
            ("install", Stage::Ready) => match self.updater.run(&version, &files) {
                Ok(()) => {
                    self.stage = Stage::Installing;
                    self.installing_since = Some(now);
                }
                Err(failure) => self.stage = Stage::Failed(failure),
            },
            _ => {}
        }
    }

    fn drop_download(&mut self) {
        if let Some(job) = self.job.take() {
            job.abort.abort();
        }
        self.stage = Stage::Offered;
    }

    /// Takes in how the download went.
    fn follow(&mut self, now: Instant) {
        if self.stage == Stage::Installing
            && self
                .installing_since
                .is_none_or(|at| (now - at).num_seconds() >= INSTALLING)
        {
            self.stage = Stage::Ready;
        }
        let Some(job) = &self.job else {
            return;
        };
        let (percent, done) = {
            let mut heard = job.heard.lock().unwrap_or_else(PoisonError::into_inner);
            (heard.percent, heard.done.take())
        };
        self.stage = match done {
            None => Stage::Downloading(percent),
            Some(Ok(())) => Stage::Ready,
            Some(Err(failure)) => Stage::Failed(failure),
        };
        if done.is_some() {
            self.job = None;
        }
    }

    fn save(&self, storage: &dyn Storage) {
        if let Ok(bytes) = serde_json::to_vec(&self.saved) {
            storage.save(FILE, Some(bytes));
        }
    }

    /// Whether to check by itself now. A time that lies ahead means the clock
    /// was set back, and counts as long ago.
    fn due(&self, now: Instant, every: u32) -> bool {
        let started = (now - self.started).num_seconds();
        if self.checking || (0..FIRST).contains(&started) {
            return false;
        }
        self.saved.checked_at.is_none_or(|at| {
            !(0..i64::from(every) * HOUR).contains(&now.timestamp().saturating_sub(at))
        })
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

    /// Takes in an answer, and starts the scheduled check when it is time.
    /// Gives back a version to tell about, once for each. With automatic checks
    /// off nothing is asked and nothing is told.
    pub fn turn(
        &mut self,
        storage: &dyn Storage,
        ask: Ask,
        done: &Arc<Notify>,
        now: Instant,
        plan: Plan,
    ) -> Option<String> {
        let automatic = plan.checks;
        let could = self.by_itself();
        let had_a_plan = self.plan.replace(plan).is_some();
        self.follow(now);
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
                    let found = found
                        .filter(|found| found.offered(self.current))
                        .map(Release::tidied);
                    let same = |release: &Option<Release>| {
                        release
                            .as_ref()
                            .map(|release| (release.version.clone(), release.files.clone()))
                    };
                    // What was fetched belongs to the release it was fetched for.
                    if same(&found) != same(&self.saved.found) {
                        self.drop_download();
                        self.updater.sweep();
                    }
                    self.saved.found = found;
                    self.save(storage);
                    if !asked {
                        self.fetch_by_itself(done, now);
                    }
                }
                // An automatic check that fails says nothing.
                Err(Unanswered) => self.failed = asked,
            }
        }
        // Just switched on: one already found is not left until the next check.
        let switched_on = had_a_plan && !could && self.by_itself() && self.saved.found.is_some();
        if automatic && (switched_on || self.due(now, plan.every)) {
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
    let name = setup_name(&version);
    let setup = format!("{}v{version}/{name}", update_install::DOWNLOADS);
    Release {
        page: format!("{PAGES}v{version}"),
        files: Some(Files {
            signature: format!("{setup}.ed25519"),
            setup,
            size: 70 * 1024 * 1024,
        }),
        notes: Notes {
            chinese: "改进与修复\n\n• 这是示例数据中的更新说明。".into(),
            english: "Improvements and fixes\n\n• These are sample release notes.".into(),
        },
        version,
    }
}

/// `--demo`'s: it downloads nothing and runs nothing.
pub struct Pretend;

impl Updater for Pretend {
    fn installs(&self) -> bool {
        true
    }
    /// Sample data only changes what the page shows.
    fn automatic(&self) -> bool {
        false
    }
    fn download(
        self: Arc<Self>,
        _: String,
        _: Files,
        _: update_install::Progress,
    ) -> Read<Result<(), Failure>> {
        Box::pin(async { Ok(()) })
    }
    fn run(&self, _: &str, _: &Files) -> Result<(), Failure> {
        Ok(())
    }
    fn sweep(&self) {}
}

/// Saved as though already checked and told, so `--demo` posts no balloon.
pub fn keep_sample(storage: &dyn Storage, now: Instant) {
    let release = sample();
    let saved = Saved {
        checked_at: Some(now.timestamp()),
        answered: true,
        told: Some(release.version.clone()),
        found: Some(release),
        tried: None,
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
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering as Count};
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

    /// The tag of a preview (Docs/windows-packaging.md), which is not the Mac's.
    #[test]
    fn a_preview_is_offered_from_its_own_tag() {
        let version = "1.24.0-preview.2";
        let tag = format!("windows-v{version}");
        let setup = setup_name(version);
        let mut preview = release(&tag, false, &[&setup, &format!("{setup}.ed25519")]);
        for asset in preview["assets"].as_array_mut().unwrap() {
            let name = asset["name"].as_str().unwrap();
            asset["browser_download_url"] =
                format!("{}{tag}/{name}", update_install::DOWNLOADS).into();
            asset["size"] = 70_000_000.into();
        }
        let body = serde_json::to_vec(&[preview]).unwrap();
        for current in ["1.24.0-preview.1", "1.23.0-build.142"] {
            let found = newest(&body, current).ok().unwrap().unwrap();
            assert_eq!(found.version, version);
            assert!(found.files.is_some(), "it can be installed");
        }
        assert!(newest(&body, "1.23.0").ok().unwrap().is_none());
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
        assert_eq!(found(&all, "1.22.0").as_deref(), Some("1.23.0"));
        let from_preview = found(&all, "1.23.0-preview.1");
        assert_eq!(from_preview.as_deref(), Some("1.23.1-preview.1"));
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
        /// "Install automatically", and the hours between checks.
        installs: AtomicBool,
        every: AtomicU32,
    }

    impl Desk {
        fn new(version: Option<&'static str>) -> Self {
            Self {
                storage: MemoryStorage::default(),
                done: Arc::default(),
                gate: Arc::new(Semaphore::new(100)),
                asked: AtomicUsize::new(0),
                version: Mutex::new(version),
                installs: AtomicBool::new(false),
                every: AtomicU32::new(24),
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
            let plan = Plan {
                checks: automatic,
                installs: self.installs.load(Count::SeqCst),
                every: self.every.load(Count::SeqCst),
            };
            updates.turn(&self.storage, &ask, &self.done, at(now), plan)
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

    const DAY: i64 = 24 * HOUR;

    #[test]
    fn the_intervals_are_the_macs_and_another_figure_is_the_nearest() {
        assert_eq!(hours(None), 2);
        for (saved, choice) in [
            (0, 1),
            (1, 1),
            (2, 2),
            (3, 2),
            (5, 6),
            (24, 24),
            (72, 72),
            (168, 168),
            (2000, 168),
        ] {
            assert_eq!(hours(Some(saved)), choice, "{saved}");
        }
    }

    #[tokio::test]
    async fn as_often_as_chosen_from_the_moment_it_is_chosen() {
        let desk = Desk::new(Some("1.0.0"));
        desk.every.store(2, Count::SeqCst);
        let mut updates = desk.open(0);
        desk.turn(&mut updates, FIRST, true);
        desk.answered(&mut updates, FIRST, true).await;
        desk.turn(&mut updates, FIRST + 2 * HOUR - 1, true);
        assert_eq!(desk.asked(), 1);
        desk.turn(&mut updates, FIRST + 2 * HOUR, true);
        desk.answered(&mut updates, FIRST + 2 * HOUR, true).await;
        assert_eq!(desk.asked(), 2);
        desk.every.store(168, Count::SeqCst);
        desk.turn(&mut updates, FIRST + 3 * DAY, true);
        assert_eq!(desk.asked(), 2);
        // A shorter one does not wait for what the longer one would have.
        desk.every.store(1, Count::SeqCst);
        desk.turn(&mut updates, FIRST + 3 * DAY + 1, true);
        assert_eq!(desk.asked(), 3);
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

    fn signed(version: &str) -> Value {
        let name = setup_name(version);
        let base = format!("{}v{version}/", update_install::DOWNLOADS);
        let mut found = release(&format!("v{version}"), false, &[]);
        found["assets"] = serde_json::json!([
            { "name": name, "size": 5, "browser_download_url": format!("{base}{name}") },
            { "name": format!("{name}.ed25519"),
              "browser_download_url": format!("{base}{name}.ed25519") },
        ]);
        found
    }

    fn one(found: Value) -> Release {
        let body = serde_json::to_vec(&[found]).unwrap();
        newest(&body, "1.0.0").ok().unwrap().unwrap()
    }

    #[test]
    fn only_a_signed_installer_from_this_repository_can_be_downloaded() {
        assert!(one(signed("2.0.0")).files.is_some());
        assert!(one(windows("2.0.0")).files.is_none());
        for (at, field, value) in [
            (
                0,
                "browser_download_url",
                serde_json::json!("https://example.com/x.exe"),
            ),
            (
                0,
                "browser_download_url",
                serde_json::json!(format!(
                    "{}v1.9.0/{}",
                    update_install::DOWNLOADS,
                    setup_name("1.9.0")
                )),
            ),
            (
                1,
                "browser_download_url",
                serde_json::json!("https://example.com/x"),
            ),
            (0, "size", serde_json::json!(0)),
            (0, "size", serde_json::json!(update_install::LARGEST + 1)),
        ] {
            let mut found = signed("2.0.0");
            found["assets"][at][field] = value;
            assert!(one(found).files.is_none(), "{field}");
        }
        for version in ["2.0.0+/../x", "2.0.0+a b"] {
            assert!(Version::parse(version).is_none(), "{version}");
        }
    }

    #[test]
    fn the_notes_are_the_readers_language_without_the_macs_install_help() {
        let body = "[中文](#cn-pulse-2.0.0) | [English](#en-pulse-2.0.0)\n\n\
            <h2 id=\"cn-pulse-2.0.0\">Pulse 2.0.0</h2>\n\n**已经在运行 1.0.0？** 会自动提示更新。\n\n\
            ## 改进与修复\n\n- **修复。** 见 [#1](https://example.com/1)。\n\n## 安装\n\n下载 dmg\n\n---\n\n\
            <h2 id=\"en-pulse-2.0.0\">Pulse 2.0.0</h2>\n\n**Already running 1.0.0?** Pulse offers it.\n\n\
            ## Fixes\n\n- **Fixed** `x` <b>.\n\n## Install\n\nDownload the dmg";
        let found = notes(body);
        assert_eq!(found.chinese, "改进与修复\n\n• 修复。 见 #1。");
        assert_eq!(found.english, "Fixes\n\n• Fixed x <b>.");
        assert_eq!(notes("Just [text").english, "Just [text");
        assert_eq!(notes("").chinese, "");
        let long = notes(&"好".repeat(NOTES_LONGEST + 9));
        assert_eq!(long.english.chars().count(), NOTES_LONGEST + 1);
    }

    /// Fetches when allowed to, and counts what it was asked for.
    #[derive(Default)]
    struct Hand {
        gate: Option<Arc<Semaphore>>,
        fails: Option<Failure>,
        fetched: AtomicUsize,
        run: AtomicUsize,
        swept: AtomicUsize,
    }

    impl Updater for Hand {
        fn installs(&self) -> bool {
            true
        }
        fn download(
            self: Arc<Self>,
            _: String,
            _: Files,
            progress: update_install::Progress,
        ) -> Read<Result<(), Failure>> {
            self.fetched.fetch_add(1, Count::SeqCst);
            Box::pin(async move {
                progress(40);
                if let Some(gate) = &self.gate {
                    let _through = gate.acquire().await;
                }
                self.fails.map_or(Ok(()), Err)
            })
        }
        fn run(&self, _: &str, _: &Files) -> Result<(), Failure> {
            self.run.fetch_add(1, Count::SeqCst);
            Ok(())
        }
        fn sweep(&self) {
            self.swept.fetch_add(1, Count::SeqCst);
        }
    }

    async fn until(desk: &Desk, updates: &mut Updates, now: i64, stage: Stage) {
        while updates.view().stage != stage {
            desk.done.notified().await;
            desk.turn(updates, now, false);
        }
    }

    /// A desk with "Install automatically" on, and a release that is signed.
    struct Signed(Desk);

    impl Signed {
        fn new() -> Self {
            let desk = Desk::new(None);
            desk.installs.store(true, Count::SeqCst);
            Self(desk)
        }
        fn turn(&self, updates: &mut Updates, now: i64) {
            let plan = Plan {
                checks: true,
                installs: self.0.installs.load(Count::SeqCst),
                every: 2,
            };
            let ask = |_| -> Read<Answer> {
                Box::pin(async {
                    newest(&serde_json::to_vec(&[signed("2.0.0")]).unwrap(), "1.0.0")
                })
            };
            updates.turn(&self.0.storage, &ask, &self.0.done, at(now), plan);
        }
        /// The first scheduled check, and its answer.
        async fn scheduled(&self, updates: &mut Updates) {
            self.turn(updates, FIRST);
            self.0.done.notified().await;
            self.turn(updates, FIRST);
        }
        async fn until(&self, updates: &mut Updates, stage: Stage) {
            while updates.view().stage != stage {
                self.0.done.notified().await;
                self.turn(updates, FIRST);
            }
        }
        fn idle(&self, updates: &mut Updates, now: i64) {
            updates.install_when_idle(&self.0.storage, &self.0.done, at(now));
        }
    }

    #[tokio::test]
    async fn switched_on_a_scheduled_check_downloads_and_idleness_installs() {
        let desk = Signed::new();
        let hand = Arc::new(Hand::default());
        let mut updates = desk.0.open(0).over(hand.clone());
        desk.scheduled(&mut updates).await;
        desk.until(&mut updates, Stage::Ready).await;
        assert!(updates.view().waits);
        // Busy: nobody says idle, so nothing runs however long it takes.
        desk.turn(&mut updates, FIRST + 1);
        assert_eq!(hand.run.load(Count::SeqCst), 0);
        desk.idle(&mut updates, FIRST + 20);
        desk.idle(&mut updates, FIRST + 40);
        assert_eq!(updates.view().stage, Stage::Installing);
        assert_eq!(hand.run.load(Count::SeqCst), 1);
        // The installer did not get far: Pulse does not try again by itself.
        desk.turn(&mut updates, FIRST + 40 + INSTALLING);
        assert_eq!(updates.view().stage, Stage::Ready);
        assert!(!updates.view().waits);
        desk.idle(&mut updates, FIRST + 60 + INSTALLING);
        assert_eq!(hand.run.load(Count::SeqCst), 1);
        // Nor after a restart, though the button still does.
        let mut again = desk.0.open(0).over(hand.clone());
        desk.scheduled(&mut again).await;
        desk.turn(&mut again, DAY);
        assert_eq!(again.view().stage, Stage::Offered);
        assert_eq!(hand.fetched.load(Count::SeqCst), 1);
    }

    #[tokio::test]
    async fn the_button_downloads_nothing_until_asked() {
        let desk = Signed::new();
        let hand = Arc::new(Hand::default());
        let mut updates = desk.0.open(0).over(hand.clone());
        desk.turn(&mut updates, 1);
        let ask = |_| -> Read<Answer> {
            Box::pin(async { newest(&serde_json::to_vec(&[signed("2.0.0")]).unwrap(), "1.0.0") })
        };
        updates.check_now(&desk.0.storage, &ask, &desk.0.done, at(1));
        desk.0.done.notified().await;
        desk.turn(&mut updates, 2);
        assert_eq!(hand.fetched.load(Count::SeqCst), 0);
        assert_eq!(updates.view().stage, Stage::Offered);
    }

    #[tokio::test]
    async fn switching_on_fetches_what_is_known_and_switching_off_waits_for_the_button() {
        let desk = Signed::new();
        desk.0.installs.store(false, Count::SeqCst);
        let hand = Arc::new(Hand::default());
        let mut updates = desk.0.open(0).over(hand.clone());
        desk.scheduled(&mut updates).await;
        assert_eq!(hand.fetched.load(Count::SeqCst), 0);
        desk.0.installs.store(true, Count::SeqCst);
        desk.turn(&mut updates, FIRST + 1);
        assert!(updates.view().checking);
        desk.until(&mut updates, Stage::Ready).await;
        desk.0.installs.store(false, Count::SeqCst);
        desk.turn(&mut updates, FIRST + 2);
        assert!(!updates.view().waits);
        desk.idle(&mut updates, FIRST + 20);
        assert_eq!(hand.run.load(Count::SeqCst), 0);
        updates.act("install", &desk.0.done, at(FIRST + 21));
        assert_eq!(hand.run.load(Count::SeqCst), 1);
    }

    #[tokio::test]
    async fn what_fails_its_check_is_never_run() {
        let desk = Signed::new();
        let hand = Arc::new(Hand {
            fails: Some(Failure::Check),
            ..Hand::default()
        });
        let mut updates = desk.0.open(0).over(hand.clone());
        desk.scheduled(&mut updates).await;
        desk.until(&mut updates, Stage::Failed(Failure::Check))
            .await;
        assert!(!updates.view().waits);
        desk.idle(&mut updates, FIRST + 20);
        assert_eq!(hand.run.load(Count::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_portable_copy_and_sample_data_fetch_nothing_by_themselves() {
        for updater in [
            Arc::new(PageOnly) as Arc<dyn Updater>,
            Arc::new(Pretend) as Arc<dyn Updater>,
        ] {
            let desk = Signed::new();
            let installs = updater.installs();
            let mut updates = desk.0.open(0).over(updater);
            desk.scheduled(&mut updates).await;
            assert_eq!(updates.view().stage, Stage::Offered);
            assert!(!updates.view().waits);
            assert_eq!(updates.view().offers_automatic, installs);
        }
    }

    async fn offered(desk: &Desk, hand: &Arc<Hand>) -> Updates {
        let mut updates = desk.open(0).over(hand.clone());
        let ask = |_| -> Read<Answer> {
            Box::pin(async { newest(&serde_json::to_vec(&[signed("2.0.0")]).unwrap(), "1.0.0") })
        };
        updates.check_now(&desk.storage, &ask, &desk.done, at(1));
        desk.done.notified().await;
        desk.turn(&mut updates, 2, false);
        assert!(updates.view().installs);
        updates
    }

    #[tokio::test]
    async fn downloading_and_installing_each_wait_for_a_click() {
        let desk = Desk::new(None);
        let hand = Arc::new(Hand::default());
        let mut updates = offered(&desk, &hand).await;
        desk.turn(&mut updates, DAY, true);
        updates.act("install", &desk.done, at(3));
        assert_eq!(
            hand.fetched.load(Count::SeqCst) + hand.run.load(Count::SeqCst),
            0
        );
        updates.act("download", &desk.done, at(3));
        updates.act("download", &desk.done, at(3));
        until(&desk, &mut updates, 4, Stage::Ready).await;
        assert_eq!(hand.fetched.load(Count::SeqCst), 1);
        assert_eq!(hand.run.load(Count::SeqCst), 0);
        updates.act("install", &desk.done, at(5));
        updates.act("install", &desk.done, at(5));
        assert_eq!(updates.view().stage, Stage::Installing);
        assert_eq!(hand.run.load(Count::SeqCst), 1);
        // Still running much later: the installer did not get far.
        desk.turn(&mut updates, 5 + INSTALLING, false);
        assert_eq!(updates.view().stage, Stage::Ready);
    }

    #[tokio::test]
    async fn a_download_can_be_cancelled_or_fail_and_be_tried_again() {
        let desk = Desk::new(None);
        let hand = Arc::new(Hand {
            gate: Some(Arc::new(Semaphore::new(0))),
            ..Hand::default()
        });
        let mut updates = offered(&desk, &hand).await;
        updates.act("download", &desk.done, at(3));
        until(&desk, &mut updates, 3, Stage::Downloading(40)).await;
        updates.act("cancel", &desk.done, at(4));
        assert_eq!(updates.view().stage, Stage::Offered);
        hand.gate.as_ref().unwrap().add_permits(1);
        desk.turn(&mut updates, 5, false);
        assert_eq!(updates.view().stage, Stage::Offered);

        let failing = Arc::new(Hand {
            fails: Some(Failure::Check),
            ..Hand::default()
        });
        let mut updates = offered(&desk, &failing).await;
        updates.act("download", &desk.done, at(6));
        until(&desk, &mut updates, 6, Stage::Failed(Failure::Check)).await;
        updates.act("install", &desk.done, at(7));
        assert_eq!(failing.run.load(Count::SeqCst), 0);
        updates.act("download", &desk.done, at(7));
        assert_eq!(updates.view().stage, Stage::Downloading(0));
    }

    #[tokio::test]
    async fn another_release_discards_what_was_fetched() {
        let desk = Desk::new(Some("3.0.0"));
        let hand = Arc::new(Hand::default());
        let mut updates = offered(&desk, &hand).await;
        updates.act("download", &desk.done, at(3));
        until(&desk, &mut updates, 3, Stage::Ready).await;
        let swept = hand.swept.load(Count::SeqCst);
        desk.press(&mut updates, 4);
        while updates.view().checking {
            desk.answered(&mut updates, 4, false).await;
        }
        assert_eq!(updates.view().stage, Stage::Offered);
        assert!(hand.swept.load(Count::SeqCst) > swept);
    }
}

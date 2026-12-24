//! When a tool on this computer last wrote something, which paces the
//! automatic refresh, and whether it is working, which the ring shows. Swift's
//! `AgentActivity` for the tools whose Windows folder is confirmed. The first
//! needs modification times only; for the second the end of a session just
//! written is read (`agent_turn`), and only what it says of the turn is kept.
//!
//! The folders are walked once, and then only what is reported as written is
//! looked at beside the sessions already known. A folder that cannot be watched
//! is walked again at every slow look, and any folder every `RESYNC_AFTER`.
use crate::{
    Instant,
    agent_turn::{self, Verdict, Wait},
};
use pulse_model::ProviderId;
use pulse_platform::{Files, Paths};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

/// Seconds between two walks of one provider's folder.
pub const RESYNC_AFTER: i64 = 5 * 60;
/// A file written within this is looked at again at every look, as Swift keeps
/// it (`Step.staleAfter`).
const KEPT_FOR: i64 = 60 * 60;
/// Far deeper than either tool nests its sessions.
const DEPTH: usize = 8;
/// A file may be written between reading the clock and looking at the file.
const AHEAD: i64 = 5;

/// A tool, its usual folder under the home folder, and where in it the
/// sessions are. Only the tools whose Windows folder is confirmed
/// (`Docs/rust-core/windows-paths.md`): Swift also watches Kiro, ZCode, Command
/// Code and Antigravity.
fn place(provider: ProviderId) -> Option<[&'static str; 3]> {
    match provider {
        ProviderId::ClaudeCode => Some(["claude", ".claude", "projects"]),
        ProviderId::Codex => Some(["codex", ".codex", "sessions"]),
        _ => None,
    }
}

pub fn is_watched(provider: ProviderId) -> bool {
    place(provider).is_some()
}

/// Where a provider's tool keeps its sessions.
pub fn folder(paths: &dyn Paths, provider: ProviderId) -> Option<PathBuf> {
    let [tool, usual, sessions] = place(provider)?;
    Some(paths.tool_folder(tool, usual).join(sessions))
}

/// What was written since the last look, as Windows reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub paths: Vec<PathBuf>,
    /// Something was missed, so only a walk can say.
    pub walk: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The newest write by any of the providers asked about.
    pub last_write: Option<Instant>,
    pub working: HashSet<ProviderId>,
    /// A session was written recently enough for its turn to be in flight, so
    /// the next look should come soon.
    pub lively: bool,
}

#[derive(Default)]
struct Known {
    walked_at: Option<Instant>,
    /// The newest file however old, and every recent one.
    files: Vec<PathBuf>,
    /// What the end of a session said, for its date and size.
    turns: HashMap<PathBuf, (Instant, u64, Verdict)>,
}

impl Known {
    fn is_working(
        &mut self,
        files: &dyn Files,
        provider: ProviderId,
        recent: &[(PathBuf, Instant)],
        now: Instant,
    ) -> bool {
        self.turns
            .retain(|path, _| recent.iter().any(|(kept, _)| kept == path));
        // Two terminals can run at once, and the newest file is not
        // necessarily the busy one.
        recent.iter().any(|(path, modified)| {
            let length = files.length(path).unwrap_or_default();
            let known = self
                .turns
                .get(path)
                .filter(|(at, size, _)| at == modified && *size == length)
                .map(|(_, _, verdict)| *verdict);
            let verdict = known.or_else(|| {
                let read = agent_turn::verdict(files, path, provider)?;
                self.turns.insert(path.clone(), (*modified, length, read));
                Some(read)
            });
            verdict
                .unwrap_or(Verdict::Unknown)
                .is_working(*modified, now)
        })
    }
}

#[derive(Default)]
pub struct AgentActivity(HashMap<ProviderId, Known>);

impl AgentActivity {
    /// Looks at `providers`, which are the switched-on ones, and at nothing
    /// else. `turns` asks for who is working as well, which reads the end of
    /// the sessions written in the last minutes. A time later than `now` (a
    /// clock set back) says nothing about how long ago it was, and is passed
    /// over so that it does not hide the other files.
    pub fn look(
        &mut self,
        files: &dyn Files,
        paths: &dyn Paths,
        providers: &HashSet<ProviderId>,
        written_since: &Written,
        turns: bool,
        now: Instant,
    ) -> Look {
        self.0.retain(|provider, _| providers.contains(provider));
        let mut look = Look::default();
        for provider in providers {
            let Some(root) = folder(paths, *provider) else {
                continue;
            };
            let known = self.0.entry(*provider).or_default();
            let due = written_since.walk
                || known
                    .walked_at
                    .is_none_or(|at| now < at || (now - at).num_seconds() >= RESYNC_AFTER);
            if due {
                known.walked_at = Some(now);
                known.files = walk(files, &root, now);
            } else {
                for path in &written_since.paths {
                    if is_session(&root, path) && !known.files.contains(path) {
                        known.files.push(path.clone());
                    }
                }
            }
            let dated: Vec<(PathBuf, Instant)> = known
                .files
                .iter()
                .filter_map(|path| Some((path.clone(), written(files, path)?)))
                .collect();
            look.last_write = dated
                .iter()
                .map(|(_, at)| *at)
                .filter(|at| *at <= now)
                .chain(look.last_write)
                .max();
            let recent: Vec<_> = dated
                .into_iter()
                .filter(|(_, at)| {
                    (-AHEAD..=Wait::Tool.grace()).contains(&(now - *at).num_seconds())
                })
                .collect();
            look.lively |= !recent.is_empty();
            if turns && known.is_working(files, *provider, &recent, now) {
                look.working.insert(*provider);
            }
        }
        look
    }
}

/// A reported path that the walk would find as well.
fn is_session(root: &Path, path: &Path) -> bool {
    path.extension().is_some_and(|kind| kind == "jsonl")
        && path.strip_prefix(root).is_ok_and(|inside| {
            inside.components().count() <= DEPTH + 1
                && inside
                    .components()
                    .all(|part| !part.as_os_str().to_string_lossy().starts_with('.'))
        })
}

/// None for a file that is gone or empty.
fn written(files: &dyn Files, path: &Path) -> Option<Instant> {
    let at = files.modified(path)?;
    files.length(path).filter(|length| *length > 0)?;
    Some(at)
}

fn walk(files: &dyn Files, root: &Path, now: Instant) -> Vec<PathBuf> {
    let mut recent = Vec::new();
    let mut older: Option<(Instant, PathBuf)> = None;
    let mut newest = None;
    let mut folders = vec![(root.to_owned(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        for path in files.list(&folder) {
            let name = path.file_name().and_then(|name| name.to_str());
            if name.is_none_or(|name| name.starts_with('.')) {
                continue;
            }
            let session = path.extension().is_some_and(|kind| kind == "jsonl");
            if session && files.is_file(&path) {
                let Some(at) = written(files, &path) else {
                    continue;
                };
                if at <= now {
                    newest = newest.max(Some(at));
                }
                if (now - at).num_seconds() <= KEPT_FOR {
                    recent.push(path);
                } else if older.as_ref().is_none_or(|(best, _)| at > *best) {
                    older = Some((at, path));
                }
            } else if depth < DEPTH && !files.is_link(&path) {
                folders.push((path, depth + 1));
            }
        }
    }
    // The newest session is the one most likely to be taken up again.
    if let Some((at, path)) = older {
        if newest == Some(at) {
            recent.push(path);
        }
    }
    recent
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeDelta;
    use pulse_platform::replay::{MemoryFiles, WindowsPaths};
    use std::sync::Mutex;

    /// The made-up files, remembering what was touched.
    #[derive(Default)]
    struct Watched {
        files: MemoryFiles,
        listed: Mutex<Vec<PathBuf>>,
        reads: Mutex<Vec<PathBuf>>,
    }

    impl Files for Watched {
        fn read(&self, _: &Path) -> Option<Vec<u8>> {
            // Never the whole of a session.
            unreachable!("a file was read")
        }
        fn read_range(&self, path: &Path, offset: u64, limit: usize) -> Option<Vec<u8>> {
            self.reads.lock().unwrap().push(path.to_owned());
            self.files.read_range(path, offset, limit)
        }
        fn length(&self, path: &Path) -> Option<u64> {
            self.files.length(path)
        }
        fn list(&self, path: &Path) -> Vec<PathBuf> {
            self.listed.lock().unwrap().push(path.to_owned());
            self.files.list(path)
        }
        fn exists(&self, path: &Path) -> bool {
            self.files.exists(path)
        }
        fn modified(&self, path: &Path) -> Option<Instant> {
            self.files.modified(path)
        }
    }

    impl Watched {
        fn put(&mut self, path: &str, at: Instant) {
            let path = Path::new("/home").join(path);
            self.files.0.insert(path, (b"{}".to_vec(), at));
        }
        fn walks(&self) -> usize {
            let listed = self.listed.lock().unwrap();
            listed
                .iter()
                .filter(|path| path.ends_with(".codex/sessions"))
                .count()
        }
    }

    fn base() -> Instant {
        Instant::from_timestamp(1_800_000_000, 0).unwrap()
    }

    fn after(seconds: i64) -> Instant {
        base() + TimeDelta::seconds(seconds)
    }

    fn only(provider: ProviderId) -> HashSet<ProviderId> {
        HashSet::from([provider])
    }

    fn home() -> WindowsPaths {
        WindowsPaths::new("/home", "/data")
    }

    fn last(watch: &mut AgentActivity, files: &Watched, seconds: i64) -> Option<Instant> {
        let providers = only(ProviderId::Codex);
        let look = watch.last_write(files, &home(), &providers, after(seconds));
        // For the time of the last write no file is opened.
        assert!(files.reads.lock().unwrap().is_empty());
        look
    }

    impl AgentActivity {
        fn last_write(
            &mut self,
            files: &dyn Files,
            paths: &dyn Paths,
            providers: &HashSet<ProviderId>,
            now: Instant,
        ) -> Option<Instant> {
            let nothing = Written::default();
            self.look(files, paths, providers, &nothing, false, now)
                .last_write
        }
    }

    fn codex_says(files: &mut Watched, path: &str, kind: &str, record: i64, file: i64) {
        let line = serde_json::json!({"timestamp": after(record), "payload": {"type": kind}});
        let held = (format!("{line}\n").into_bytes(), after(file));
        files.files.0.insert(Path::new("/home").join(path), held);
    }

    fn turns(
        watch: &mut AgentActivity,
        files: &Watched,
        paths: &[&str],
        seconds: i64,
    ) -> (bool, bool) {
        let written = Written {
            paths: paths
                .iter()
                .map(|path| Path::new("/home").join(path))
                .collect(),
            walk: false,
        };
        let providers = only(ProviderId::Codex);
        let look = watch.look(files, &home(), &providers, &written, true, after(seconds));
        (look.working.contains(&ProviderId::Codex), look.lively)
    }

    // AgentActivityTests.cachedActivity
    #[test]
    fn a_turn_ends_when_it_says_so_or_after_its_grace() {
        const ONE: &str = ".codex/sessions/one.jsonl";
        const TWO: &str = ".codex/sessions/nested/two.jsonl";
        let mut files = Watched::default();
        codex_says(&mut files, ONE, "task_started", 0, 0);
        let mut watch = AgentActivity::default();
        assert_eq!(turns(&mut watch, &files, &[], 0), (true, true));
        assert_eq!(turns(&mut watch, &files, &[], 90), (true, true));
        assert_eq!(turns(&mut watch, &files, &[], 91), (false, true));
        // The same bytes are not read again.
        assert_eq!(files.reads.lock().unwrap().len(), 1);
        // The size alone gives a change away.
        codex_says(&mut files, ONE, "task_complete", 0, 0);
        assert_eq!(turns(&mut watch, &files, &[], 0), (false, true));
        // A new session, as it is reported, with no walk.
        codex_says(&mut files, TWO, "function_call", 0, -1);
        assert_eq!(turns(&mut watch, &files, &[], 92), (false, true));
        assert_eq!(turns(&mut watch, &files, &[TWO], 94), (true, true));
        assert_eq!(files.walks(), 1);
        files.files.0.clear();
        assert_eq!(turns(&mut watch, &files, &[], 96), (false, false));
    }

    #[test]
    fn a_file_written_while_it_is_looked_at_counts() {
        let mut files = Watched::default();
        codex_says(
            &mut files,
            ".codex/sessions/one.jsonl",
            "task_started",
            1,
            1,
        );
        let mut watch = AgentActivity::default();
        assert_eq!(turns(&mut watch, &files, &[], 0), (true, true));
        // One far ahead comes from a clock that was set back.
        codex_says(
            &mut files,
            ".codex/sessions/one.jsonl",
            "task_started",
            1,
            900,
        );
        assert_eq!(turns(&mut watch, &files, &[], 0), (false, false));
    }

    #[test]
    fn what_was_missed_is_walked_for_and_other_files_are_ignored() {
        const NEW: &str = ".codex/sessions/new.jsonl";
        let mut files = Watched::default();
        let mut watch = AgentActivity::default();
        assert_eq!(turns(&mut watch, &files, &[], 0), (false, false));
        codex_says(&mut files, NEW, "task_started", 1, 1);
        codex_says(
            &mut files,
            ".codex/sessions/.h/a.jsonl",
            "task_started",
            1,
            1,
        );
        codex_says(&mut files, ".codex/sessions/a.json", "task_started", 1, 1);
        codex_says(&mut files, ".claude/a.jsonl", "task_started", 1, 1);
        let others = [
            ".codex/sessions/.h/a.jsonl",
            ".codex/sessions/a.json",
            ".claude/a.jsonl",
        ];
        assert_eq!(turns(&mut watch, &files, &others, 2), (false, false));
        let missed = Written {
            paths: Vec::new(),
            walk: true,
        };
        let providers = only(ProviderId::Codex);
        let look = watch.look(&files, &home(), &providers, &missed, true, after(3));
        assert!(look.working.contains(&ProviderId::Codex));
        assert_eq!(files.walks(), 2);
    }

    // AgentActivityTests.quietDiscoveryWalksOnce, writtenPathsWithoutWalk
    #[test]
    fn a_recent_session_is_seen_at_once_and_a_new_one_at_the_next_walk() {
        let mut files = Watched::default();
        files.put(".codex/sessions/2027/01/15/one.jsonl", base());
        let mut watch = AgentActivity::default();
        assert_eq!(last(&mut watch, &files, 0), Some(base()));
        files.put(".codex/sessions/2027/01/15/one.jsonl", after(20));
        assert_eq!(last(&mut watch, &files, 30), Some(after(20)));
        files.put(".codex/sessions/2027/01/16/two.jsonl", after(40));
        assert_eq!(last(&mut watch, &files, 60), Some(after(20)));
        assert_eq!(files.walks(), 1);
        assert_eq!(last(&mut watch, &files, RESYNC_AFTER), Some(after(40)));
        assert_eq!(files.walks(), 2);
    }

    // AgentActivityTests.writtenPathsWithoutWalk: a resumed session
    #[test]
    fn the_newest_session_is_kept_however_old() {
        let mut files = Watched::default();
        files.put(".codex/sessions/a/old.jsonl", after(-90_000));
        files.put(".codex/sessions/a/older.jsonl", after(-100_000));
        let mut watch = AgentActivity::default();
        assert_eq!(last(&mut watch, &files, 0), Some(after(-90_000)));
        files.put(".codex/sessions/a/old.jsonl", after(10));
        assert_eq!(last(&mut watch, &files, 30), Some(after(10)));
    }

    #[test]
    fn a_folder_that_was_moved_is_followed() {
        let mut files = Watched::default();
        files.put(".codex/sessions/one.jsonl", after(-50));
        files.put("elsewhere/sessions/two.jsonl", after(-90));
        let paths = home().moved("codex", "/home/elsewhere");
        let mut watch = AgentActivity::default();
        let at = watch.last_write(&files, &paths, &only(ProviderId::Codex), base());
        assert_eq!(at, Some(after(-90)));
    }

    // AgentActivityTests.cachedActivity: a deleted file
    #[test]
    fn a_deleted_file_stops_counting() {
        let mut files = Watched::default();
        files.put(".codex/sessions/one.jsonl", base());
        let mut watch = AgentActivity::default();
        assert_eq!(last(&mut watch, &files, 0), Some(base()));
        files.files.0.clear();
        assert_eq!(last(&mut watch, &files, 30), None);
    }

    #[test]
    fn switched_off_and_unwatched_providers_are_never_looked_at() {
        let mut files = Watched::default();
        files.put(".claude/projects/p/s.jsonl", base());
        files.put(".kiro/sessions/cli/s.jsonl", base());
        let mut watch = AgentActivity::default();
        assert_eq!(last(&mut watch, &files, 0), None);
        let none = HashSet::from([ProviderId::Kiro]);
        assert_eq!(watch.last_write(&files, &home(), &none, base()), None);
        let listed = files.listed.lock().unwrap();
        assert!(listed.iter().all(|path| path.starts_with("/home/.codex")));
    }

    #[test]
    fn a_missing_folder_an_empty_file_and_other_files_are_not_activity() {
        let mut files = Watched::default();
        let mut watch = AgentActivity::default();
        assert_eq!(last(&mut watch, &files, 0), None);
        files.put(".codex/sessions/notes.txt", base());
        files.put(".codex/sessions/.hidden.jsonl", base());
        files.put(".codex/history.jsonl", base());
        let empty = Path::new("/home/.codex/sessions/empty.jsonl").to_owned();
        files.files.0.insert(empty, (Vec::new(), base()));
        assert_eq!(last(&mut watch, &files, RESYNC_AFTER), None);
    }

    #[test]
    fn a_time_in_the_future_says_nothing_and_hides_nothing() {
        let mut files = Watched::default();
        files.put(".codex/sessions/ahead.jsonl", after(86_400));
        let mut watch = AgentActivity::default();
        assert_eq!(last(&mut watch, &files, 0), None);
        files.put(".codex/sessions/now.jsonl", after(-5));
        assert_eq!(last(&mut watch, &files, RESYNC_AFTER), Some(after(-5)));
    }

    #[test]
    fn a_clock_set_back_walks_again() {
        let mut files = Watched::default();
        files.put(".codex/sessions/one.jsonl", after(-7_200));
        let mut watch = AgentActivity::default();
        assert!(last(&mut watch, &files, 0).is_some());
        // An hour earlier: the walk in hand is from the future.
        assert_eq!(last(&mut watch, &files, -3_600), Some(after(-7_200)));
        assert_eq!(files.walks(), 2);
    }
}

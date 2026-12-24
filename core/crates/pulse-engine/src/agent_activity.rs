//! When a tool on this computer last wrote something, which is what paces the
//! automatic refresh. The part of Swift's `AgentActivity` that feeds
//! `AdaptiveRefresh`: its newest modification time, never a file's contents.
//!
//! The Mac walks its folders once and then reads what FSEvents reports. There
//! is no such stream here, so between walks only the files that were recently
//! written are looked at again; a new session, or an old one taken up again,
//! waits for the next walk (Swift's `resyncAfter`).
use crate::Instant;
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

#[derive(Default)]
struct Known {
    walked_at: Option<Instant>,
    /// The newest file however old, and every recent one.
    files: Vec<PathBuf>,
}

#[derive(Default)]
pub struct AgentActivity(HashMap<ProviderId, Known>);

impl AgentActivity {
    /// The newest write by any of `providers`, which are the switched-on ones;
    /// nothing else is looked at. A time later than `now` (a clock set back)
    /// says nothing about how long ago it was, and is passed over so that it
    /// does not hide the other files.
    pub fn last_write(
        &mut self,
        files: &dyn Files,
        paths: &dyn Paths,
        providers: &HashSet<ProviderId>,
        now: Instant,
    ) -> Option<Instant> {
        self.0.retain(|provider, _| providers.contains(provider));
        let mut newest = None;
        for provider in providers {
            let Some([tool, usual, sessions]) = place(*provider) else {
                continue;
            };
            let known = self.0.entry(*provider).or_default();
            let due = known
                .walked_at
                .is_none_or(|at| now < at || (now - at).num_seconds() >= RESYNC_AFTER);
            if due {
                known.walked_at = Some(now);
                known.files = walk(files, &paths.tool_folder(tool, usual).join(sessions), now);
            }
            newest = known
                .files
                .iter()
                .filter_map(|path| written(files, path))
                .filter(|at| *at <= now)
                .chain(newest)
                .max();
        }
        newest
    }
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
    }

    impl Files for Watched {
        fn read(&self, _: &Path) -> Option<Vec<u8>> {
            // Activity is never read out of a log.
            unreachable!("a file was read")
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
        watch.last_write(files, &home(), &providers, after(seconds))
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

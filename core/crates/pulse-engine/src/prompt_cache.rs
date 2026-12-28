//! When the prompt cache behind Claude Code's live sessions lapses. Swift's
//! `PromptCacheLapse.swift`: the last request plus the tier that session last
//! wrote, both read from the log and nothing assumed.
use crate::{
    Instant, ProviderId,
    usage_ledger::{UsageLedgerReader, UsageProject},
};
use chrono::{DateTime, TimeDelta, Utc};
use pulse_platform::Files;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const HOUR: i64 = 3_600;
const FIVE_MINUTES: i64 = 300;
/// Past this, a lapsed cache is not worth a line: the session is over.
const STALE_AFTER: i64 = 24 * HOUR;
/// Longer between a message and its reply, and the two are not a pair.
const LONGEST_RESPONSE: i64 = 20 * 60;
/// Enough of a session's end to hold its last few replies.
const TAIL: usize = 512 * 1024;
/// Where a conversation's opening prompt is, in all but the longest pastes.
const HEAD: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lapse {
    pub last_request: Instant,
    /// Seconds: an hour or five minutes.
    pub lifetime: i64,
}

impl Lapse {
    pub fn expires_at(&self) -> Instant {
        self.last_request + TimeDelta::seconds(self.lifetime)
    }
    pub fn is_worth_saying(&self, now: Instant) -> bool {
        now - self.expires_at() < TimeDelta::seconds(STALE_AFTER)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// A rename, the opening prompt cut to a line, or the folder it ran in.
    pub name: Option<String>,
    /// The folder it ran in, when `name` is something else.
    pub project: Option<String>,
    pub lapse: Lapse,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptCache {
    /// Soonest to lapse first.
    pub live: Vec<Session>,
    /// The newest session's lapse, when no session's cache was alive.
    pub last_lapsed: Option<Lapse>,
}

impl PromptCache {
    /// Filtered again when it is shown, so one that lapses in between is gone.
    pub fn alive(&self, now: Instant) -> Vec<&Session> {
        self.live
            .iter()
            .filter(|session| session.lapse.expires_at() > now)
            .collect()
    }

    pub fn lapsed(&self) -> Option<Lapse> {
        self.last_lapsed.or_else(|| {
            self.live
                .iter()
                .map(|session| session.lapse)
                .max_by_key(Lapse::expires_at)
        })
    }
}

/// Main sessions sit one folder down (`projects/<project>/<id>.jsonl`);
/// anything deeper is a subagent's. Only files written in the last hour can
/// hold a live cache, so only those and the newest are opened.
pub fn read(files: &dyn Files, home: &Path, now: Instant) -> PromptCache {
    read_folder(files, &home.join(".claude"), now)
}

/// The same, with Claude Code's own folder given, which may have been moved.
pub fn read_folder(files: &dyn Files, claude: &Path, now: Instant) -> PromptCache {
    let mut found: Vec<(PathBuf, Instant)> = Vec::new();
    for project in files.list(&claude.join("projects")) {
        for file in files.list(&project) {
            if file.extension().is_some_and(|kind| kind == "jsonl") && files.is_file(&file) {
                if let Some(modified) = files.modified(&file) {
                    found.push((file, modified));
                }
            }
        }
    }
    let Some(newest) = found.iter().max_by_key(|(_, at)| *at).cloned() else {
        return PromptCache::default();
    };
    let mut result = PromptCache::default();
    let mut newest_was_read = false;
    for (file, modified) in &found {
        if now - *modified > TimeDelta::seconds(HOUR + 60) {
            continue;
        }
        let read = session(files, file);
        if *file == newest.0 {
            newest_was_read = true;
            result.last_lapsed = read.as_ref().map(|session| session.lapse);
        }
        result
            .live
            .extend(read.filter(|session| session.lapse.expires_at() > now));
    }
    result
        .live
        .sort_by_key(|session| session.lapse.expires_at());
    if !result.live.is_empty() {
        result.last_lapsed = None;
    } else if !newest_was_read {
        result.last_lapsed = session(files, &newest.0).map(|session| session.lapse);
    }
    result
}

fn session(files: &dyn Files, file: &Path) -> Option<Session> {
    let size = files.length(file)?;
    let start = size.saturating_sub(TAIL as u64);
    let tail = files.read_range(file, start, TAIL)?;
    let tail = String::from_utf8_lossy(&tail);
    let lapse = lapse(&tail)?;
    let (mut title, mut cwd) = names(&tail, start == 0);
    if start > 0 && (title.is_none() || cwd.is_none()) {
        if let Some(head) = files.read_range(file, 0, HEAD) {
            let opening = names(&String::from_utf8_lossy(&head), true);
            title = title.or(opening.0);
            cwd = cwd.or(opening.1);
        }
    }
    let project = || {
        UsageProject::new(cwd.as_deref())
            .or_else(|| UsageLedgerReader::project(file, ProviderId::ClaudeCode))
            .map(|project| project.name)
    };
    let project = project();
    let (name, project) = match title {
        Some(title) => (Some(title), project),
        None => (project, None),
    };
    Some(Session {
        name,
        project,
        lapse,
    })
}

/// A rename (the last one) over the opening prompt, and the folder. In a tail
/// the first message is only the latest turn's, which names nothing.
fn names(text: &str, starts_at_beginning: bool) -> (Option<String>, Option<String>) {
    let (mut title, mut opening, mut cwd) = (None, None, None);
    for line in text.lines() {
        let Ok(root) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let word = |key: &str| root.get(key).and_then(Value::as_str);
        if cwd.is_none() {
            cwd = word("cwd").filter(|cwd| !cwd.is_empty()).map(str::to_owned);
        }
        if let Some(renamed) = word("customTitle").and_then(UsageLedgerReader::title) {
            title = Some(renamed);
        }
        if opening.is_none()
            && word("type") == Some("user")
            && root.get("isSidechain").and_then(Value::as_bool) != Some(true)
        {
            opening = UsageLedgerReader::text(root.get("message").and_then(|m| m.get("content")))
                .and_then(|text| UsageLedgerReader::title(&text));
        }
    }
    (title.or(opening.filter(|_| starts_at_beginning)), cwd)
}

fn date(value: Option<&Value>) -> Option<Instant> {
    DateTime::parse_from_rfc3339(value?.as_str()?)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

/// From the end backwards: the latest reply that touched the cache gives the
/// time, and the latest one that wrote to it gives the tier. None when no tier
/// is stated in reach, since it would have to be assumed.
fn lapse(text: &str) -> Option<Lapse> {
    let lines: Vec<&str> = text.lines().collect();
    let mut last_request = None;
    for line in lines.iter().rev().filter(|line| line.contains("\"usage\"")) {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if entry.get("type").and_then(Value::as_str) != Some("assistant")
            || entry.get("isSidechain").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let Some(usage) = entry.get("message").and_then(|m| m.get("usage")) else {
            continue;
        };
        let count = |from: Option<&Value>, key: &str| {
            from.and_then(|from| from.get(key))
                .and_then(Value::as_i64)
                .unwrap_or(0)
        };
        if last_request.is_none() {
            let touched = count(Some(usage), "cache_read_input_tokens") > 0
                || count(Some(usage), "cache_creation_input_tokens") > 0;
            let Some(replied) = date(entry.get("timestamp")).filter(|_| touched) else {
                continue;
            };
            last_request = Some(request_time(&entry, replied, &lines).unwrap_or(replied));
        }
        let wrote = usage.get("cache_creation");
        for (tier, lifetime) in [
            ("ephemeral_1h_input_tokens", HOUR),
            ("ephemeral_5m_input_tokens", FIVE_MINUTES),
        ] {
            if count(wrote, tier) > 0 {
                return last_request.map(|last_request| Lapse {
                    last_request,
                    lifetime,
                });
            }
        }
    }
    None
}

/// The time of the message that prompted the reply: a cache is counted from the
/// request, and a reply is logged only when it has finished.
fn request_time(reply: &Value, replied: Instant, lines: &[&str]) -> Option<Instant> {
    let parent = |entry: &Value| {
        entry
            .get("parentUuid")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let mut wanted = parent(reply);
    // One response is a handful of lines; a longer chain is not one.
    for _ in 0..64 {
        let id = wanted?;
        let needle = format!("\"uuid\":\"{id}\"");
        let entry = lines
            .iter()
            .rev()
            .filter(|line| line.contains(&needle))
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find(|entry| entry.get("uuid").and_then(Value::as_str) == Some(&id))?;
        if entry.get("type").and_then(Value::as_str) != Some("assistant") {
            let at = date(entry.get("timestamp"))?;
            let gap = (replied - at).num_milliseconds();
            return (0..=LONGEST_RESPONSE * 1_000).contains(&gap).then_some(at);
        }
        wanted = parent(&entry);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::system::SystemFiles;
    use serde_json::json;

    fn at(text: &str) -> Instant {
        date(Some(&json!(text))).unwrap()
    }
    fn reply(id: &str, parent: &str, time: &str, usage: Value) -> String {
        json!({"uuid": id, "parentUuid": parent, "type": "assistant", "timestamp": time,
               "message": {"usage": usage}})
        .to_string()
    }
    fn user(id: &str, time: &str, text: &str) -> String {
        json!({"uuid": id, "type": "user", "timestamp": time, "cwd": "/work/pulse",
               "message": {"content": text}})
        .to_string()
    }

    #[test]
    fn counted_from_the_request_on_the_tier_last_written() {
        let text = [
            user("u1", "2026-12-23T10:00:00.000Z", "Hello"),
            reply(
                "a1",
                "u1",
                "2026-12-23T10:00:30.000Z",
                json!({"cache_creation_input_tokens": 9,
                       "cache_creation": {"ephemeral_1h_input_tokens": 9}}),
            ),
            user("u2", "2026-12-23T10:05:00.000Z", "Again"),
            reply(
                "a2",
                "u2",
                "2026-12-23T10:06:00.000Z",
                json!({"cache_read_input_tokens": 9}),
            ),
        ]
        .join("\n");
        assert_eq!(
            lapse(&text),
            Some(Lapse {
                last_request: at("2026-12-23T10:05:00Z"),
                lifetime: HOUR
            })
        );
    }

    #[test]
    fn a_tier_that_is_not_stated_is_not_assumed() {
        let text = reply(
            "a",
            "u",
            "2026-12-23T10:06:00Z",
            json!({"cache_read_input_tokens": 9}),
        );
        assert_eq!(lapse(&text), None);
    }

    #[test]
    fn a_request_too_far_back_leaves_the_reply_s_own_time() {
        let text = [
            user("u1", "2026-12-23T09:00:00Z", "Hello"),
            reply(
                "a1",
                "u1",
                "2026-12-23T10:00:00Z",
                json!({"cache_creation_input_tokens": 9,
                       "cache_creation": {"ephemeral_5m_input_tokens": 9}}),
            ),
        ]
        .join("\n");
        assert_eq!(
            lapse(&text),
            Some(Lapse {
                last_request: at("2026-12-23T10:00:00Z"),
                lifetime: FIVE_MINUTES
            })
        );
    }

    #[test]
    fn sessions_are_read_named_and_left_out_once_lapsed() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".claude/projects/-work-pulse");
        std::fs::create_dir_all(folder.join("a/subagents")).unwrap();
        let now = Utc::now();
        let asked = now - TimeDelta::minutes(10);
        let text = [
            user("u1", &asked.to_rfc3339(), "Build the panel"),
            reply(
                "a1",
                "u1",
                &(asked + TimeDelta::seconds(9)).to_rfc3339(),
                json!({"cache_creation_input_tokens": 9,
                       "cache_creation": {"ephemeral_1h_input_tokens": 9}}),
            ),
        ]
        .join("\n");
        std::fs::write(folder.join("a.jsonl"), &text).unwrap();
        std::fs::write(folder.join("a/subagents/b.jsonl"), &text).unwrap();
        let read = read(&SystemFiles, home.path(), now);
        assert_eq!(read.live.len(), 1);
        assert_eq!(read.live[0].name.as_deref(), Some("Build the panel"));
        assert_eq!(read.live[0].project.as_deref(), Some("pulse"));
        assert_eq!(read.alive(now).len(), 1);
        let later = now + TimeDelta::hours(2);
        assert!(read.alive(later).is_empty());
        assert!(
            read.lapsed()
                .is_some_and(|lapse| lapse.is_worth_saying(later))
        );
        assert!(
            !read
                .lapsed()
                .unwrap()
                .is_worth_saying(now + TimeDelta::hours(30))
        );
    }

    #[test]
    fn no_sessions_say_nothing() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(
            read(&SystemFiles, home.path(), Utc::now()),
            PromptCache::default()
        );
    }
}

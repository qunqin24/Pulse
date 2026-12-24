//! Whether an agent's turn is still in flight, from the end of its session
//! file. A port of the verdicts in Swift's `AgentActivity`.
//!
//! "Written to just now" is wrong however long "just now" is: a slow tool
//! writes nothing for minutes, and a finished turn would keep the mark going.
//! Both tools say outright where a turn stands: Claude Code with the
//! `stop_reason` of each answer, Codex with the events round each turn.
use crate::Instant;
use pulse_model::ProviderId;
use pulse_platform::Files;
use serde_json::Value;
use std::path::Path;

/// Enough of a session's end to hold a record that decides.
const TAIL: usize = 128 * 1024;
/// Seconds, for a file whose end says nothing that is understood.
const UNKNOWN_FORMAT: i64 = 30;

/// What a turn in flight waits for, which decides how long its claim may
/// outlive the record that made it: a session that died never says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// A build or a test writes nothing while it runs.
    Tool,
    /// 99% of answers come within 70 seconds.
    Model,
}

impl Wait {
    pub const fn grace(self) -> i64 {
        match self {
            Self::Tool => 5 * 60,
            Self::Model => 90,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// As of the record's own time; None when it carries none.
    Working(Wait, Option<Instant>),
    Finished,
    Unknown,
}

impl Verdict {
    /// Timed from the record rather than the file, which Claude Code goes on
    /// writing titles and modes to long after a turn has ended.
    pub fn is_working(self, modified: Instant, now: Instant) -> bool {
        let (since, grace) = match self {
            Self::Working(wait, at) => (at.unwrap_or(modified), wait.grace()),
            Self::Finished => return false,
            Self::Unknown => (modified, UNKNOWN_FORMAT),
        };
        (now - since).num_seconds() <= grace
    }
}

/// None when the file cannot be read or holds no whole line yet, which is worth
/// asking again.
pub fn verdict(files: &dyn Files, path: &Path, provider: ProviderId) -> Option<Verdict> {
    let length = files.length(path)?;
    let start = length.saturating_sub(TAIL as u64);
    let bytes = files.read_range(path, start, TAIL)?;
    let mut lines = bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty());
    if start > 0 {
        // Most likely half a line.
        lines.next();
    }
    let mut lines = lines.rev().peekable();
    lines.peek()?;
    let found = lines
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find_map(|record| match provider {
            ProviderId::ClaudeCode => claude_code(&record),
            ProviderId::Codex => codex(&record),
            _ => Some(Verdict::Finished),
        });
    Some(found.unwrap_or(Verdict::Unknown))
}

fn text<'a>(record: &'a Value, place: &str) -> Option<&'a str> {
    record.pointer(place)?.as_str()
}

fn stamp(record: &Value) -> Option<Instant> {
    record["timestamp"].as_str()?.parse().ok()
}

/// None for a record that says nothing about the turn, such as a title.
fn claude_code(record: &Value) -> Option<Verdict> {
    match record["type"].as_str()? {
        "assistant" => Some(match text(record, "/message/stop_reason") {
            Some("tool_use") => Verdict::Working(Wait::Tool, stamp(record)),
            Some(_) => Verdict::Finished,
            // A subagent's, written into the same file as it goes.
            None => Verdict::Working(Wait::Model, stamp(record)),
        }),
        "user" => {
            let text = record
                .pointer("/message/content")
                .map(said)
                .unwrap_or_default();
            // An interruption is a user's record too, and so are what a command
            // run in Claude Code itself printed and the summary a compaction
            // leaves. No model answers these.
            let ends = text.contains("[Request interrupted by user")
                || record["isCompactSummary"] == true
                || [
                    "<local-command-stdout>",
                    "<local-command-stderr>",
                    "<bash-stdout>",
                    "<bash-stderr>",
                ]
                .iter()
                .any(|mark| text.trim_start().starts_with(mark));
            Some(if ends {
                Verdict::Finished
            } else {
                Verdict::Working(Wait::Model, stamp(record))
            })
        }
        "system" if record["subtype"] == "local_command" => Some(Verdict::Finished),
        _ => None,
    }
}

fn said(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn codex(record: &Value) -> Option<Verdict> {
    match text(record, "/payload/type")? {
        "task_complete" | "turn_aborted" => Some(Verdict::Finished),
        "function_call" | "custom_tool_call" | "local_shell_call" | "web_search_call"
        | "tool_search_call" => Some(Verdict::Working(Wait::Tool, stamp(record))),
        "task_started"
        | "function_call_output"
        | "custom_tool_call_output"
        | "tool_search_output" => Some(Verdict::Working(Wait::Model, stamp(record))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::MemoryFiles;
    use serde_json::json;

    const STAMP: &str = "2027-01-15T08:00:00.000Z";

    fn at() -> Instant {
        STAMP.parse().unwrap()
    }

    fn judge(provider: ProviderId, bytes: Vec<u8>) -> Option<Verdict> {
        let mut files = MemoryFiles::default();
        files.0.insert("/s.jsonl".into(), (bytes, at()));
        verdict(&files, Path::new("/s.jsonl"), provider)
    }

    fn lines(records: &[Value]) -> Vec<u8> {
        records
            .iter()
            .flat_map(|record| format!("{record}\n").into_bytes())
            .collect()
    }

    fn claude(records: &[Value]) -> Verdict {
        judge(ProviderId::ClaudeCode, lines(records)).unwrap()
    }

    fn answered(stop: Value) -> Value {
        json!({"type": "assistant", "timestamp": STAMP, "message": {"stop_reason": stop, "content": []}})
    }

    fn user(content: Value) -> Value {
        json!({"type": "user", "timestamp": STAMP, "message": {"role": "user", "content": content}})
    }

    const MODEL: fn() -> Verdict = || Verdict::Working(Wait::Model, Some(at()));

    #[test]
    fn claude_code_says_where_a_turn_stands() {
        let tool = Verdict::Working(Wait::Tool, Some(at()));
        assert_eq!(claude(&[answered(json!("tool_use"))]), tool);
        assert_eq!(claude(&[answered(json!("end_turn"))]), Verdict::Finished);
        assert_eq!(claude(&[answered(Value::Null)]), MODEL());
        assert_eq!(claude(&[user(json!("fix it"))]), MODEL());
        assert_eq!(
            claude(&[user(json!([{"type": "tool_result", "content": "x"}]))]),
            MODEL()
        );
        // Bookkeeping after the end of a turn does not begin another.
        let title = json!({"type": "custom-title", "customTitle": "x"});
        assert_eq!(
            claude(&[answered(json!("end_turn")), title]),
            Verdict::Finished
        );
        let stopped =
            json!([{"type": "text", "text": "[Request interrupted by user for tool use]"}]);
        assert_eq!(claude(&[user(stopped)]), Verdict::Finished);
    }

    // AgentActivityTests.claudeLocalCommands
    #[test]
    fn what_claude_code_does_by_itself_is_not_a_turn() {
        let done = answered(json!("end_turn"));
        let output = json!({"type": "system", "subtype": "local_command", "timestamp": STAMP});
        assert_eq!(claude(&[done.clone(), output]), Verdict::Finished);
        let compacting = user(json!("<command-name>/compact</command-name>"));
        let boundary = json!({"type": "system", "subtype": "compact_boundary"});
        assert_eq!(
            claude(&[done.clone(), compacting.clone(), boundary]),
            MODEL()
        );
        let mut summary = user(json!("This session is being continued"));
        summary["isCompactSummary"] = json!(true);
        assert_eq!(claude(&[compacting, summary]), Verdict::Finished);
        for printed in [
            " <local-command-stdout>Compacted </local-command-stdout>",
            "<bash-stdout>a</bash-stdout><bash-stderr></bash-stderr>",
        ] {
            assert_eq!(
                claude(&[done.clone(), user(json!(printed))]),
                Verdict::Finished
            );
        }
    }

    #[test]
    fn codex_brackets_each_turn() {
        let last = |kind: &str| {
            let record = json!({"timestamp": STAMP, "payload": {"type": kind}});
            let usage = json!({"timestamp": STAMP, "type": "token_usage_record", "payload": {}});
            judge(ProviderId::Codex, lines(&[record, usage])).unwrap()
        };
        assert_eq!(last("task_started"), MODEL());
        assert_eq!(last("function_call_output"), MODEL());
        assert_eq!(
            last("local_shell_call"),
            Verdict::Working(Wait::Tool, Some(at()))
        );
        assert_eq!(last("task_complete"), Verdict::Finished);
        assert_eq!(last("turn_aborted"), Verdict::Finished);
        assert_eq!(last("something_new"), Verdict::Unknown);
    }

    #[test]
    fn only_the_end_is_read_and_half_a_line_is_not_a_record() {
        let mut long = lines(&[json!({"payload": {"type": "task_started"}})]);
        long.extend(vec![b'x'; TAIL + 10]);
        long.extend(b"\n{}\n");
        // The turn began before what is read.
        assert_eq!(judge(ProviderId::Codex, long), Some(Verdict::Unknown));
        let mut cut = lines(&[json!({"payload": {"type": "task_complete"}})]);
        cut.extend(b"{\"payload\":{\"type\":\"task_st");
        assert_eq!(judge(ProviderId::Codex, cut), Some(Verdict::Finished));
        assert_eq!(judge(ProviderId::Codex, Vec::new()), None);
    }

    #[test]
    fn a_claim_lasts_as_long_as_what_it_waits_for() {
        let after = |seconds| at() + chrono::TimeDelta::seconds(seconds);
        for (verdict, last) in [
            (Verdict::Working(Wait::Model, Some(at())), 90),
            (Verdict::Working(Wait::Tool, Some(at())), 300),
            (Verdict::Unknown, 30),
        ] {
            assert!(verdict.is_working(at(), after(last)));
            assert!(!verdict.is_working(at(), after(last + 1)));
        }
        // The record's time counts, not that of the file it is in.
        let dead = Verdict::Working(Wait::Model, Some(at()));
        assert!(!dead.is_working(after(200), after(200)));
        assert!(!Verdict::Finished.is_working(at(), at()));
    }
}

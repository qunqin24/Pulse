//! PiTranscript: shared by the Pi family, Prime and MiniMax Code.
use crate::{TokenTally, support::*};
use pulse_engine::Instant;
use pulse_platform::Files;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Transcript {
    pub path: PathBuf,
    pub id: Option<String>,
    pub cwd: Option<String>,
    pub parent_session: Option<String>,
    pub rlm_depth: Option<i64>,
    pub session_info_name: Option<String>,
    pub messages: Vec<Message>,
    pub attributions: Vec<Attribution>,
}
pub struct Message {
    pub id: Option<String>,
    pub response_id: Option<String>,
    pub timestamp: Option<Instant>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub tally: TokenTally,
    pub unclassified: i64,
}
pub struct Attribution {
    pub id: Option<String>,
    pub target_id: Option<String>,
    pub child_usage: TokenTally,
    pub aggregate_usage: TokenTally,
}

pub fn usage(v: &Value) -> UsageParts {
    let n = |key: &str| v.get(key).and_then(count).unwrap_or_default();
    let tally = TokenTally {
        input: n("input"),
        output: n("output"),
        cache_read: n("cacheRead"),
        cache_write: n("cacheWrite"),
        ..Default::default()
    };
    UsageParts {
        unclassified: unclassified_remainder(v.get("totalTokens").and_then(count), tally.total()),
        tally,
    }
}

fn field(v: &Value, key: &str) -> Option<String> {
    text(v.get(key)?).map(str::to_owned)
}

pub fn parse(fs: &dyn Files, path: &Path) -> Transcript {
    let mut file = Transcript {
        path: path.to_owned(),
        ..Default::default()
    };
    let Some(data) = fs.read(path) else {
        return file;
    };
    let mut rows = json_lines(&data);
    let Some(header) = rows.find(|row| row.get("type").and_then(Value::as_str) != Some("title"))
    else {
        return file;
    };
    if header.get("type").and_then(Value::as_str) != Some("session") {
        return file;
    }
    file.id = field(&header, "id");
    if file.id.is_none() {
        return file;
    }
    file.cwd = field(&header, "cwd");
    file.parent_session = field(&header, "parentSession");
    file.rlm_depth = header.get("rlmDepth").and_then(count);
    for row in rows {
        match row.get("type").and_then(Value::as_str) {
            Some("session_info") => {
                if let Some(name) = field(&row, "name") {
                    file.session_info_name = Some(name);
                }
            }
            Some("message") => {
                let Some(m) = row.get("message") else {
                    continue;
                };
                if m.get("role").and_then(Value::as_str) != Some("assistant") {
                    continue;
                }
                let Some(raw) = m.get("usage").filter(|v| v.is_object()) else {
                    continue;
                };
                let parts = usage(raw);
                if parts.tally.total() == 0 && parts.unclassified == 0 {
                    continue;
                }
                let time = |v: &Value| timestamp(v, false);
                file.messages.push(Message {
                    id: field(&row, "id"),
                    response_id: field(m, "responseId"),
                    timestamp: row
                        .get("timestamp")
                        .and_then(time)
                        .or_else(|| m.get("timestamp").and_then(time)),
                    provider: field(m, "provider"),
                    model: field(m, "model"),
                    tally: parts.tally,
                    unclassified: parts.unclassified,
                });
            }
            Some("child_usage_attributed") => {
                let (Some(child), Some(aggregate)) =
                    (row.get("childUsage"), row.get("aggregateUsage"))
                else {
                    continue;
                };
                if !child.is_object() || !aggregate.is_object() {
                    continue;
                }
                let child_usage = usage(child).tally;
                let aggregate_usage = usage(aggregate).tally;
                if child_usage.total() > 0 || aggregate_usage.total() > 0 {
                    file.attributions.push(Attribution {
                        id: field(&row, "id"),
                        target_id: field(&row, "targetId"),
                        child_usage,
                        aggregate_usage,
                    });
                }
            }
            _ => (),
        }
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::MemoryFiles;

    // SessionLogReadersTests.piReadsBuckets, bareTotalIsUnclassified,
    // malformedHeaderDiscardsFile
    #[test]
    fn buckets_and_header() {
        let path = Path::new("session.jsonl");
        let mut fs = MemoryFiles::default();
        let row = r#"{"type":"message","id":"m1","message":{"role":"assistant","model":"gpt-5","usage":{"input":100,"output":40,"cacheRead":30,"cacheWrite":20,"reasoning":12}}}"#;
        fs.0.insert(path.to_owned(), (row.into(), Instant::UNIX_EPOCH));
        assert!(parse(&fs, path).messages.is_empty());
        let input = format!("{{\"type\":\"session\",\"id\":\"sess-a\"}}\n{row}");
        fs.0.insert(path.to_owned(), (input.into(), Instant::UNIX_EPOCH));
        let file = parse(&fs, path);
        assert_eq!(file.id.as_deref(), Some("sess-a"));
        assert_eq!(file.messages.len(), 1);
        let message = file.messages.first().unwrap();
        assert_eq!(message.model.as_deref(), Some("gpt-5"));
        assert_eq!(message.tally.total(), 190);
        assert_eq!(message.unclassified, 0);
        let raw = usage(&serde_json::json!({"totalTokens":77}));
        assert_eq!(raw.tally, TokenTally::default());
        assert_eq!(raw.unclassified, 77);
    }
}

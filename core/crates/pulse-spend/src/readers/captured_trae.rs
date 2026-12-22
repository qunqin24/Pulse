//! Trae's dumped usage API pages: a raw JSON array reconciled per content.
use crate::{
    AgentUsageRecord, Read, Reader, Records, TokenTally,
    support::{self, digest, files, json, reconcile, text, timestamp},
};
use pulse_engine::Instant;
use pulse_platform::Env;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn timestamp_key(at: &Instant) -> String {
    format!("{}.{:09}", at.timestamp(), at.timestamp_subsec_nanos())
}

fn signature(record: &AgentUsageRecord) -> String {
    format!(
        "{}:{}:{}:{}:{}:{}:{}",
        record.session_id.as_deref().unwrap_or_default(),
        timestamp_key(&record.timestamp),
        record.model,
        record.tally.input,
        record.tally.cache_write,
        record.tally.cache_read,
        record.tally.output
    )
}

fn spaced(value: &str) -> String {
    value
        .split([' ', '_'])
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn normalized(name: &str) -> String {
    let trimmed = name.trim();
    let lower = trimmed.to_lowercase();
    if lower.starts_with("gpt-5")
        || lower.starts_with("gemini 3.1")
        || lower.starts_with("gemini-3.1")
    {
        return spaced(&lower);
    }
    if lower == "glm 5.1" || lower == "glm-5.1" {
        return "glm-5.1".to_owned();
    }
    if lower.starts_with("claude sonnet 4.5") {
        return spaced(&lower.replace("4.5", "4-5"));
    }
    if lower.starts_with("claude sonnet 4.6") {
        return spaced(&lower.replace("4.6", "4-6"));
    }
    trimmed.to_owned()
}

fn model_name(session: &Value) -> String {
    if let Some(name) = session.get("model_name").and_then(text) {
        return name.to_owned();
    }
    if let Some(mode) = session.get("mode").and_then(text) {
        return format!("trae-{mode}");
    }
    "trae-unknown".to_owned()
}

fn replay_distinct(fs: &dyn pulse_platform::Files, mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    let mut seen = std::collections::HashSet::new();
    let mut distinct = Vec::new();
    for path in paths {
        let Some(data) = fs.read(&path) else {
            continue;
        };
        if seen.insert(digest(&data)) {
            distinct.push(path);
        }
    }
    distinct
}

fn records_at(fs: &dyn pulse_platform::Files, path: &Path) -> Vec<AgentUsageRecord> {
    let Some(Value::Array(items)) = json(fs, path) else {
        return Vec::new();
    };
    if !items.iter().all(Value::is_object) {
        return Vec::new();
    }
    let mut records = Vec::new();
    for session in items {
        let Some(session_id) = session.get("session_id").and_then(text) else {
            continue;
        };
        let Some(at) = session
            .get("usage_time")
            .and_then(|v| timestamp(v, false))
            .filter(|at| *at > Instant::UNIX_EPOCH)
        else {
            continue;
        };
        let extra = session.get("extra_info").filter(|v| v.is_object());
        let field = |key: &str| {
            extra
                .and_then(|v| v.get(key))
                .and_then(support::count)
                .unwrap_or(0)
        };
        let tally = TokenTally {
            input: field("input_token"),
            cache_write: field("cache_write_token"),
            cache_read: field("cache_read_token"),
            output: field("output_token"),
            ..Default::default()
        };
        if tally.total() <= 0 {
            continue;
        }
        records.push(AgentUsageRecord {
            timestamp: at,
            model: normalized(&model_name(&session)),
            tally,
            session_id: Some(session_id.to_owned()),
            ..Default::default()
        });
    }
    records
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let candidates = files(env.files.as_ref(), roots, &["json"], &[], &[]);
    let distinct = replay_distinct(env.files.as_ref(), candidates);
    let per_file: Vec<Vec<AgentUsageRecord>> = distinct
        .iter()
        .map(|path| records_at(env.files.as_ref(), path))
        .collect();
    let (mut records, overlapped) = reconcile(&per_file, signature);
    if overlapped {
        for record in &mut records {
            record.is_partial = true;
        }
    }
    records.into()
}

pub const READER: Reader = Reader {
    clients: &["trae"],
    inputs: None,
    read: read as Records,
};

#[cfg(test)]
mod tests {
    use super::*;

    // CapturedUsageReadersTests.trae
    #[test]
    fn display_names() {
        let auto = serde_json::json!({"mode": "auto"});
        assert_eq!(model_name(&auto), "trae-auto");
        assert_eq!(normalized("Claude Sonnet 4.5"), "claude-sonnet-4-5");
    }
}

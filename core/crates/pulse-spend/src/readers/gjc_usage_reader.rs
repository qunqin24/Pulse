//! Gajae Code's (`gjc`) JSONL session files.
use crate::{Read, support};
use pulse_engine::{AgentUsageRecord, Instant, TokenTally};
use pulse_platform::Env;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

pub const READER: crate::Reader = crate::Reader {
    clients: &["gjc"],
    inputs: None,
    read,
};

fn object<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|v| v.is_object())
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(support::text)
}

fn count(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(support::count)
}

fn lines(data: &[u8]) -> Vec<&[u8]> {
    data.split(|&b| b == b'\n')
        .filter(|line| !line.is_empty())
        .collect()
}

fn parse_line(line: &[u8]) -> Option<Value> {
    serde_json::from_slice::<Value>(line)
        .ok()
        .filter(Value::is_object)
}

fn timestamp(message: &Value, event: &Value) -> Option<Instant> {
    message
        .get("timestamp")
        .and_then(|v| support::event_time(v, true))
        .or_else(|| {
            event
                .get("timestamp")
                .and_then(|v| support::event_time(v, false))
        })
}

fn stem(file: &Path) -> String {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.strip_suffix(".jsonl")
        .or_else(|| name.strip_suffix(".json"))
        .unwrap_or(&name)
        .to_owned()
}

pub fn records(env: &Env, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let mut records = Vec::new();
    let mut seen_files: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for file in support::files(env.files.as_ref(), roots, &["jsonl"], &[], &[]) {
        let Some(data) = env.files.read(&file) else {
            continue;
        };
        let digest = support::digest(&data);
        let parsed = lines(&data);
        let mut header_id: Option<String> = None;
        let mut workspace: Option<String> = None;
        for line in &parsed {
            let Some(event) = parse_line(line) else {
                continue;
            };
            if text(&event, "type") != Some("session") {
                continue;
            }
            if header_id.is_none() {
                header_id = text(&event, "id").map(str::to_owned);
            }
            if workspace.is_none() {
                workspace = text(&event, "cwd").map(str::to_owned);
            }
        }

        if let Some(id) = &header_id {
            let name = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mirror = format!("{id}|{name}");
            let entries = seen_files.entry(mirror).or_default();
            if entries.contains(&digest) {
                continue;
            }
            entries.insert(digest);
        }

        let session = header_id.clone().unwrap_or_else(|| stem(&file));
        for line in &parsed {
            let Some(event) = parse_line(line) else {
                continue;
            };
            if text(&event, "type") != Some("message") {
                continue;
            }
            let Some(message) = object(&event, "message") else {
                continue;
            };
            if text(message, "role").map(str::to_lowercase).as_deref() != Some("assistant") {
                continue;
            }
            let Some(usage) = object(message, "usage") else {
                continue;
            };
            let Some(model) = text(message, "model") else {
                continue;
            };
            let Some(timestamp) = timestamp(message, &event) else {
                continue;
            };
            let tally = TokenTally {
                input: count(usage, "input").unwrap_or(0),
                cache_write: count(usage, "cacheWrite").unwrap_or(0),
                cache_read: count(usage, "cacheRead").unwrap_or(0),
                output: count(usage, "output").unwrap_or(0),
                ..Default::default()
            };
            let identity = text(&event, "id").map(|id| format!("gjc:{session}:{id}"));
            let record = AgentUsageRecord {
                timestamp,
                model: model.to_owned(),
                tally,
                session_id: Some(session.clone()),
                session_name: Some(session.clone()),
                title: None,
                project: workspace.clone(),
                deduplication_id: identity,
                provider: None,
                unclassified_tokens: 0,
                is_aggregate: false,
                is_partial: false,
            };
            if let Some(record) = support::structured(record) {
                records.push(record);
            }
        }
    }
    records
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    records(env, roots).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    // StructuredLogReadersTests.environmentOverrides: GJC data-home root
    #[test]
    fn stem_and_lines() {
        assert_eq!(stem(Path::new("/a/session.jsonl")), "session");
        assert_eq!(stem(Path::new("/a/session.json")), "session");
        assert_eq!(lines(b"a\n\nb\n").len(), 2);
    }
}

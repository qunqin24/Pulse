//! Fx's per-session usage snapshot.
use crate::{Read, support};
use pulse_engine::{AgentUsageRecord, TokenTally};
use pulse_platform::Env;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub const READER: crate::Reader = crate::Reader {
    clients: &["fx"],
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

fn json_file(env: &Env, file: &Path) -> Option<Value> {
    let data = env.files.read(file)?;
    serde_json::from_slice::<Value>(&data)
        .ok()
        .filter(Value::is_object)
}

fn titles(env: &Env, roots: &[PathBuf]) -> BTreeMap<String, String> {
    let mut titles = BTreeMap::new();
    for file in support::files(env.files.as_ref(), roots, &[], &["index.json"], &[]) {
        let Some(root) = json_file(env, &file) else {
            continue;
        };
        let Some(sessions) = object(&root, "sessions").and_then(Value::as_object) else {
            continue;
        };
        for (id, value) in sessions {
            if let Some(title) = text(value, "title") {
                titles.insert(id.clone(), title.to_owned());
            }
        }
    }
    titles
}

fn sidecar(env: &Env, file: &Path) -> Option<Value> {
    let directory = file.parent()?;
    json_file(env, &directory.join("session.json"))
}

pub fn records(env: &Env, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let mut records = Vec::new();
    let titles = titles(env, roots);

    for file in support::files(env.files.as_ref(), roots, &[], &["usage-v2.json"], &[]) {
        let Some(root) = json_file(env, &file) else {
            continue;
        };
        let Some(snapshot) = object(&root, "snapshot") else {
            continue;
        };
        let directory = file.parent().unwrap_or_else(|| Path::new(""));
        let session_id = text(&root, "session_id")
            .map(str::to_owned)
            .unwrap_or_else(|| {
                directory
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
        let sidecar = sidecar(env, &file);
        let timestamp = sidecar
            .as_ref()
            .and_then(|s| s.get("updated_at_ms"))
            .and_then(|v| support::event_time(v, true))
            .or_else(|| {
                sidecar
                    .as_ref()
                    .and_then(|s| s.get("created_at_ms"))
                    .and_then(|v| support::event_time(v, true))
            });
        let Some(timestamp) = timestamp else {
            continue;
        };
        let workspace = sidecar
            .as_ref()
            .and_then(|s| text(s, "workspace_root"))
            .map(str::to_owned);
        let title = titles.get(&session_id).cloned();

        let models = snapshot
            .get("models")
            .and_then(Value::as_array)
            .filter(|models| !models.is_empty() && models.iter().all(Value::is_object));
        if let Some(models) = models {
            for entry in models {
                let reasoning = count(entry, "reasoning_tokens").unwrap_or(0);
                let tally = TokenTally {
                    input: count(entry, "input_tokens").unwrap_or(0),
                    cache_write: count(entry, "cache_write_tokens").unwrap_or(0),
                    cache_read: count(entry, "cache_read_tokens").unwrap_or(0),
                    output: support::output(
                        count(entry, "output_tokens").unwrap_or(0),
                        reasoning,
                        support::Reasoning::Unknown,
                    ),
                    ..Default::default()
                };
                let model = text(entry, "model").unwrap_or("fx-unknown").to_owned();
                let dedup = format!("fx:{session_id}:{model}");
                let record = AgentUsageRecord {
                    timestamp,
                    model,
                    tally,
                    session_id: Some(session_id.clone()),
                    session_name: Some(session_id.clone()),
                    title: title.clone(),
                    project: workspace.clone(),
                    deduplication_id: Some(dedup),
                    provider: None,
                    unclassified_tokens: 0,
                    is_aggregate: true,
                    is_partial: reasoning > 0,
                };
                if let Some(record) = support::structured(record) {
                    records.push(record);
                }
            }
        } else {
            let reasoning = count(snapshot, "reasoning_tokens").unwrap_or(0);
            let tally = TokenTally {
                input: count(snapshot, "input_tokens").unwrap_or(0),
                cache_write: count(snapshot, "cache_write_tokens").unwrap_or(0),
                cache_read: count(snapshot, "cache_read_tokens").unwrap_or(0),
                output: support::output(
                    count(snapshot, "output_tokens").unwrap_or(0),
                    reasoning,
                    support::Reasoning::Unknown,
                ),
                ..Default::default()
            };
            let record = AgentUsageRecord {
                timestamp,
                model: "fx-unknown".into(),
                tally,
                session_id: Some(session_id.clone()),
                session_name: Some(session_id.clone()),
                title,
                project: workspace,
                deduplication_id: Some(format!("fx:{session_id}:fx-unknown")),
                provider: None,
                unclassified_tokens: 0,
                is_aggregate: true,
                is_partial: reasoning > 0,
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

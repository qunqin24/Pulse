use crate::{AgentUsageRecord, Read, Reader, TokenTally, support::*};
use pulse_platform::{Env, Files};
use serde_json::Value;
use std::path::PathBuf;

pub const READER: Reader = Reader {
    clients: &["mux"],
    inputs: None,
    read: read,
};

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    Read::from(records(env.files.as_ref(), roots))
}

fn records(fs: &dyn Files, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let mut records = Vec::new();
    for file in files(fs, roots, &[], &["session-usage.json"], &[]) {
        let Some(root) = json(fs, &file).filter(|v| v.is_object()) else {
            continue;
        };
        let last_request = root.get("lastRequest").filter(|v| v.is_object());
        let Some(timestamp) = last_request
            .and_then(|request| request.get("timestamp"))
            .and_then(|value| event_time(value, true))
        else {
            continue;
        };
        let Some(by_model) = root.get("byModel").and_then(Value::as_object) else {
            continue;
        };
        let session_id = file
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        let fallback_model = last_request
            .and_then(|request| request.get("model"))
            .and_then(text)
            .map(str::to_owned);

        let mut keys: Vec<&String> = by_model.keys().collect();
        keys.sort();
        for key in keys {
            let Some(entry) = by_model.get(key).filter(|v| v.is_object()) else {
                continue;
            };
            let reasoning = bucket(entry, "reasoning").unwrap_or(0);
            let tally = TokenTally {
                input: bucket(entry, "input").unwrap_or(0),
                cache_write: bucket(entry, "cacheCreate").unwrap_or(0),
                cache_read: bucket(entry, "cached").unwrap_or(0),
                output: output(
                    bucket(entry, "output").unwrap_or(0),
                    reasoning,
                    Reasoning::Unknown,
                ),
                ..Default::default()
            };
            let model = model_name(key).or_else(|| fallback_model.clone());
            let omitted_reasoning = reasoning > 0;

            let candidate = AgentUsageRecord {
                timestamp,
                model: model.unwrap_or_default(),
                tally,
                session_id: Some(session_id.clone()),
                session_name: Some(session_id.clone()),
                deduplication_id: Some(format!("mux:{session_id}:{key}")),
                is_aggregate: true,
                is_partial: omitted_reasoning,
                ..Default::default()
            };
            if let Some(record) = structured(candidate) {
                records.push(record);
            }
        }
    }
    records
}

/// `"<provider>:<model>"` → the model after the first colon.
fn model_name(key: &str) -> Option<String> {
    match key.split_once(':') {
        Some((_, model)) => non_blank(model).map(str::to_owned),
        None => non_blank(key).map(str::to_owned),
    }
}

/// A named bucket's `tokens`, where the bucket is `{ tokens, cost_usd }`.
fn bucket(entry: &Value, key: &str) -> Option<i64> {
    entry
        .get(key)
        .filter(|v| v.is_object())
        .and_then(|object| object.get("tokens"))
        .and_then(count)
}

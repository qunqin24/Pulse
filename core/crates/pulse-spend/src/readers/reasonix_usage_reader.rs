//! Reasonix's daily stats files.
use crate::{Read, support};
use pulse_engine::{AgentUsageRecord, TokenTally};
use pulse_platform::Env;
use serde_json::Value;
use std::path::PathBuf;

pub const READER: crate::Reader = crate::Reader {
    clients: &["reasonix"],
    inputs: None,
    read,
};

fn count(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(support::count)
}

fn lines(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    data.split(|&b| b == b'\n').filter(|line| !line.is_empty())
}

pub fn records(env: &Env, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let mut records = Vec::new();
    for file in support::files(env.files.as_ref(), roots, &["jsonl"], &[], &[]) {
        let Some(data) = env.files.read(&file) else {
            continue;
        };
        let path = env.files.canonical(&file).to_string_lossy().into_owned();
        let mut line_index = 0i64;
        for line in lines(&data) {
            line_index += 1;
            let Some(row) = serde_json::from_slice::<Value>(line)
                .ok()
                .filter(Value::is_object)
            else {
                continue;
            };
            if row.get("turn").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(model) = row.get("model").and_then(support::text) else {
                continue;
            };
            let total = count(&row, "total");
            let requests = count(&row, "requests");
            if total.unwrap_or(0) <= 0 && requests.unwrap_or(0) <= 0 {
                continue;
            }
            let Some(timestamp) = row.get("ts").and_then(|v| support::event_time(v, false)) else {
                continue;
            };
            let prompt = count(&row, "prompt");
            let completion = count(&row, "completion");
            let reasoning = count(&row, "reasoning").unwrap_or(0);
            let cache_read = count(&row, "cache_hit").unwrap_or(0);

            let (tally, unclassified) = if prompt.is_none() && completion.is_none() {
                (TokenTally::default(), total.unwrap_or(0))
            } else {
                let miss = count(&row, "cache_miss").unwrap_or(0);
                let input = if miss > 0 {
                    miss
                } else {
                    prompt.unwrap_or(0).saturating_sub(cache_read).max(0)
                };
                let reported_completion = completion.unwrap_or(0);
                (
                    TokenTally {
                        input,
                        cache_write: 0,
                        cache_read,
                        output: support::output(
                            reported_completion,
                            reasoning.min(reported_completion),
                            support::Reasoning::IncludedInOutput,
                        ),
                        ..Default::default()
                    },
                    0,
                )
            };
            let record = AgentUsageRecord {
                timestamp,
                model: model.to_owned(),
                tally,
                session_id: Some(format!("reasonix-stats:{path}")),
                session_name: Some("reasonix".into()),
                title: None,
                project: None,
                deduplication_id: Some(format!(
                    "reasonix:{path}:{line_index}:{}:{}",
                    requests.unwrap_or(0),
                    total.unwrap_or(0)
                )),
                provider: None,
                unclassified_tokens: unclassified,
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

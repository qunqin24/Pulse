//! Captured MiniMax Code headless `stream-json` output.
use crate::{
    AgentUsageRecord, Read, Reader, Records, TokenTally,
    support::{count, files, text},
};
use pulse_engine::{Instant, swift_date};
use pulse_platform::Env;
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone)]
struct UsageEntry {
    input: i64,
    output: i64,
    cache_read: i64,
    cache_write: i64,
    unclassified: i64,
    timestamp: Option<Instant>,
    identity: Option<String>,
}

struct TurnResult {
    session: String,
    model: String,
}

fn identity(message: &Value) -> Option<String> {
    ["id", "messageId", "responseId"]
        .into_iter()
        .find_map(|key| message.get(key).and_then(text).map(str::to_owned))
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                trimmed.parse::<f64>().ok()
            }
        }
        _ => None,
    }
}

fn date(value: Option<&Value>) -> Option<Instant> {
    let raw = number(value?)?;
    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }
    let seconds = if raw < 10_000_000_000.0 {
        raw
    } else {
        raw / 1000.0
    };
    if !seconds.is_finite() {
        return None;
    }
    swift_date::unix(seconds)
}

fn entry(usage: &Value, at: Option<Instant>, identity: Option<String>) -> Option<UsageEntry> {
    let bucket_keys = [
        "inputTokens",
        "outputTokens",
        "cacheReadTokens",
        "cacheWriteTokens",
    ];
    let has_buckets = bucket_keys.into_iter().any(|key| usage.get(key).is_some());
    let total = usage.get("totalTokens").and_then(count).unwrap_or(0);
    if has_buckets {
        let input = usage.get("inputTokens").and_then(count).unwrap_or(0);
        let output = usage.get("outputTokens").and_then(count).unwrap_or(0);
        let cache_read = usage.get("cacheReadTokens").and_then(count).unwrap_or(0);
        let cache_write = usage.get("cacheWriteTokens").and_then(count).unwrap_or(0);
        let sum = input
            .saturating_add(output)
            .saturating_add(cache_read)
            .saturating_add(cache_write);
        if sum > 0 {
            return Some(UsageEntry {
                input,
                output,
                cache_read,
                cache_write,
                unclassified: 0,
                timestamp: at,
                identity,
            });
        }
        if total > 0 {
            return Some(UsageEntry {
                input: 0,
                output: 0,
                cache_read: 0,
                cache_write: 0,
                unclassified: total,
                timestamp: at,
                identity,
            });
        }
        return None;
    }
    if total > 0 {
        return Some(UsageEntry {
            input: 0,
            output: 0,
            cache_read: 0,
            cache_write: 0,
            unclassified: total,
            timestamp: at,
            identity,
        });
    }
    None
}

fn merge(
    entry: UsageEntry,
    turn: &str,
    buffered: &mut BTreeMap<String, Vec<UsageEntry>>,
    positions: &mut BTreeMap<String, BTreeMap<String, usize>>,
) {
    if let Some(identity) = entry.identity.as_ref() {
        let index = positions
            .get(turn)
            .and_then(|map| map.get(identity))
            .copied();
        if let Some(index) = index {
            if let Some(entries) = buffered.get_mut(turn) {
                if index < entries.len() {
                    entries[index] = entry;
                    return;
                }
            }
        }
    }
    let entries = buffered.entry(turn.to_owned()).or_default();
    let index = entries.len();
    entries.push(entry);
    if let Some(identity) = entries.last().and_then(|entry| entry.identity.clone()) {
        positions
            .entry(turn.to_owned())
            .or_default()
            .insert(identity, index);
    }
}

fn objects(data: &[u8]) -> impl Iterator<Item = Value> + '_ {
    const BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];
    data.split(|&b| b == b'\n').filter_map(move |line| {
        let line = line.strip_prefix(&BOM).unwrap_or(line);
        serde_json::from_slice::<Value>(line)
            .ok()
            .filter(Value::is_object)
    })
}

fn records_at(data: &[u8]) -> Vec<AgentUsageRecord> {
    let mut buffered: BTreeMap<String, Vec<UsageEntry>> = BTreeMap::new();
    let mut positions: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut results: BTreeMap<String, TurnResult> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();

    for object in objects(data) {
        let Some(kind) = object.get("type").and_then(text) else {
            continue;
        };
        if kind == "message" {
            let Some(message) = object.get("message").filter(|v| v.is_object()) else {
                continue;
            };
            if message.get("role").and_then(text) != Some("assistant") {
                continue;
            }
            let Some(turn) = message.get("turnId").and_then(text) else {
                continue;
            };
            let Some(usage) = message.get("usage").filter(|v| v.is_object()) else {
                continue;
            };
            let Some(entry) = entry(usage, date(message.get("timestamp")), identity(message))
            else {
                continue;
            };
            if !buffered.contains_key(turn) {
                order.push(turn.to_owned());
            }
            merge(entry, turn, &mut buffered, &mut positions);
        } else if kind == "exec.result" {
            let Some(session) = object.get("sessionId").and_then(text) else {
                continue;
            };
            let Some(turn) = object.get("turnId").and_then(text) else {
                continue;
            };
            let Some(model) = object.get("model").filter(|v| v.is_object()) else {
                continue;
            };
            if model.get("providerId").and_then(text).is_none() {
                continue;
            }
            let Some(model_id) = model.get("modelId").and_then(text) else {
                continue;
            };
            results.insert(
                turn.to_owned(),
                TurnResult {
                    session: session.to_owned(),
                    model: model_id.to_owned(),
                },
            );
        }
    }

    let mut records = Vec::new();
    for turn in &order {
        let (Some(result), Some(entries)) = (results.get(turn), buffered.get(turn)) else {
            continue;
        };
        for (index, entry) in entries.iter().enumerate() {
            let Some(at) = entry.timestamp else {
                continue;
            };
            records.push(AgentUsageRecord {
                timestamp: at,
                model: result.model.clone(),
                tally: TokenTally {
                    input: entry.input,
                    cache_write: entry.cache_write,
                    cache_read: entry.cache_read,
                    output: entry.output,
                    ..Default::default()
                },
                session_id: Some(result.session.clone()),
                unclassified_tokens: entry.unclassified,
                deduplication_id: Some(format!(
                    "mcode:{}:{}:{}:{}:{}:{}:{}",
                    result.session,
                    turn,
                    index,
                    entry.input,
                    entry.output,
                    entry.cache_read,
                    entry.cache_write
                )),
                ..Default::default()
            });
        }
    }
    records
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let mut records = Vec::new();
    for path in files(env.files.as_ref(), roots, &["jsonl"], &[], &[]) {
        let Some(data) = env.files.read(&path) else {
            continue;
        };
        records.extend(records_at(&data));
    }
    records.into()
}

pub const READER: Reader = Reader {
    clients: &["mcode"],
    inputs: None,
    read: read as Records,
};

use crate::support;
use pulse_engine::{AgentUsageRecord, TokenTally};
use pulse_platform::Env;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const READER: crate::Reader = crate::Reader {
    clients: &["antigravity"],
    inputs: None,
    read: read_roots,
};

fn read_roots(env: &Env, _client: &str, roots: &[PathBuf]) -> crate::Read {
    records(env.files.as_ref(), roots).into()
}

fn records(fs: &dyn pulse_platform::Files, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let files = support::files(fs, roots, &["jsonl"], &[], &[]);
    let mut records = Vec::new();
    for file in files {
        records.extend(records_at(fs, &file));
    }
    records
}

fn clamp(value: Option<&Value>) -> i64 {
    value.and_then(support::count).unwrap_or(0).max(0)
}

fn is_placeholder(model: &str) -> bool {
    model.to_lowercase().starts_with("model_placeholder_")
}

fn records_at(fs: &dyn pulse_platform::Files, file: &Path) -> Vec<AgentUsageRecord> {
    let data = fs.read(file).unwrap_or_default();
    let mut fallback_model: Option<String> = None;
    let mut records = Vec::new();
    for line in support::json_lines(&data) {
        let Some(kind) = line.get("type").and_then(support::text) else {
            continue;
        };
        if kind == "session_meta" {
            fallback_model = line
                .get("modelId")
                .and_then(support::text)
                .map(str::to_owned);
            continue;
        }
        if kind != "usage" {
            continue;
        }
        let Some(session) = line.get("sessionId").and_then(support::text) else {
            continue;
        };
        let Some(at) = line
            .get("timestamp")
            .and_then(|v| support::event_time(v, true))
        else {
            continue;
        };
        let model = line
            .get("modelId")
            .and_then(support::text)
            .map(str::to_owned)
            .or_else(|| fallback_model.clone());
        let Some(model) = model.filter(|m| !is_placeholder(m)) else {
            continue;
        };
        let tally = TokenTally {
            input: clamp(line.get("input")),
            cache_write: clamp(line.get("cacheWrite")),
            cache_read: clamp(line.get("cacheRead")),
            output: clamp(line.get("output")),
            ..Default::default()
        };
        if tally.total() <= 0 {
            continue;
        }
        let partial = clamp(line.get("reasoning")) > 0;
        let dedup = line
            .get("responseId")
            .and_then(support::text)
            .map(|response| format!("antigravity:{response}"));
        records.push(AgentUsageRecord {
            timestamp: at,
            model,
            tally,
            session_id: Some(session.to_owned()),
            deduplication_id: dedup,
            is_partial: partial,
            ..Default::default()
        });
    }
    records
}

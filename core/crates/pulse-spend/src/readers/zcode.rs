use crate::{AgentUsageRecord, Environment, Read, TokenTally, support};
use pulse_platform::Env;
use rusqlite::types::ValueRef;
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

pub const READER: crate::Reader = crate::Reader {
    clients: &["zcode"],
    inputs: Some(inputs),
    read: records,
};

fn inputs(env: &Env, _client: &str, _vars: &Environment) -> Vec<PathBuf> {
    let home = env.paths.home();
    vec![
        home.join(".zcode/projects"),
        home.join(".zcode/cli/db/db.sqlite"),
    ]
}

fn records(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let files = support::files(env.files.as_ref(), roots, &["jsonl"], &["db.sqlite"], &[]);
    let mut records = Vec::new();
    for file in files {
        if file.extension().and_then(|s| s.to_str()) == Some("jsonl") {
            records.extend(jsonl(env, &file));
        } else if file.file_name().and_then(|s| s.to_str()) == Some("db.sqlite") {
            records.extend(database(env, &file));
        }
    }
    records.sort_by_key(|record| record.timestamp);
    records.into()
}

fn jsonl(env: &Env, file: &Path) -> Vec<AgentUsageRecord> {
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned();
    let Some(data) = env.files.read(file) else {
        return Vec::new();
    };
    let empty = Value::Object(serde_json::Map::new());
    let mut records = Vec::new();
    for (index, row) in support::json_lines(&data).enumerate() {
        let Some(timestamp) = row
            .get("timestamp")
            .and_then(|value| support::timestamp(value, true))
        else {
            continue;
        };
        let Some(model) = row
            .get("model")
            .and_then(support::text)
            .and_then(support::model_id)
            .map(str::to_owned)
        else {
            continue;
        };
        let usage = row.get("usage").filter(|v| v.is_object()).unwrap_or(&empty);
        let mut parts = usage_of(usage);
        if parts.tally.total() <= 0 && parts.unclassified <= 0 {
            let token_usage = row
                .get("token_usage")
                .filter(|v| v.is_object())
                .unwrap_or(&empty);
            parts = usage_of(token_usage);
        }
        if parts.tally.total() <= 0 && parts.unclassified <= 0 {
            continue;
        }
        let session = row
            .get("sessionId")
            .and_then(support::text)
            .map(str::to_owned)
            .unwrap_or_else(|| stem.clone());
        let seconds = interval_seconds(timestamp);
        records.push(AgentUsageRecord {
            timestamp,
            model,
            tally: parts.tally,
            session_id: Some(session.clone()),
            session_name: None,
            title: None,
            project: None,
            deduplication_id: Some(format!(
                "zcode:{}:{index}:{session}:{}",
                pulse_platform::path_text(file),
                swift_double(seconds)
            )),
            provider: None,
            unclassified_tokens: parts.unclassified,
            is_aggregate: false,
            is_partial: false,
        });
    }
    records
}

fn usage_of(usage: &Value) -> support::UsageParts {
    let count = |keys: &[&str]| support::first_count(usage, keys);
    support::Counts {
        input: count(&["input_tokens", "prompt_tokens", "inputTokens"]),
        output: count(&["output_tokens", "completion_tokens", "outputTokens"]),
        cache_read: count(&["input_cache_read", "cache_read_tokens", "cacheReadTokens"]),
        cache_write: count(&[
            "input_cache_creation",
            "cache_write_tokens",
            "cacheCreationTokens",
        ]),
        reasoning: count(&["reasoningTokens", "reasoning_tokens"]),
        total: count(&["totalTokens", "total_tokens"]),
        exclusive_input: None,
    }
    .combine(true)
}

fn database(env: &Env, file: &Path) -> Vec<AgentUsageRecord> {
    let Some(db) = support::database(env.files.as_ref(), file) else {
        return Vec::new();
    };
    let columns = support::columns(&db, "model_usage");
    if columns.is_empty() {
        return Vec::new();
    }
    let has_session = table_exists(&db, "session");
    let prefix = if has_session { "mu." } else { "" };
    let mut labels: Vec<&str> = Vec::new();
    let mut expressions: Vec<String> = Vec::new();
    for name in [
        "id",
        "session_id",
        "model_id",
        "started_at",
        "completed_at",
        "input_tokens",
        "output_tokens",
        "reasoning_tokens",
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
        "computed_total_tokens",
    ] {
        if columns.contains(name) {
            labels.push(name);
            expressions.push(format!("{prefix}{name}"));
        }
    }
    if has_session {
        labels.push("directory");
        labels.push("path");
        expressions.push("s.directory".to_owned());
        expressions.push("s.path".to_owned());
    }
    let mut indices: HashMap<&str, usize> = HashMap::new();
    for (position, label) in labels.iter().enumerate() {
        indices.insert(label, position);
    }
    let sql = format!(
        "SELECT {} FROM model_usage{}",
        expressions.join(", "),
        if has_session {
            " mu LEFT JOIN session s ON s.id = mu.session_id"
        } else {
            ""
        }
    );
    let Ok(mut statement) = db.prepare(&sql) else {
        return Vec::new();
    };
    let Ok(mut rows) = statement.query([]) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        let text = |label: &str| -> Option<String> {
            let index = *indices.get(label)?;
            column_text(row, index)
        };
        let started = text("started_at").and_then(|value| timestamp_text(&value));
        let completed = text("completed_at").and_then(|value| timestamp_text(&value));
        let Some(timestamp) = started.or(completed) else {
            continue;
        };
        let Some(session_id) = text("session_id") else {
            continue;
        };
        let count = |label: &str| {
            text(label)
                .and_then(|value| parse_count(&value))
                .unwrap_or(0)
        };
        let raw_input = count("input_tokens");
        let raw_output = count("output_tokens");
        let cache_read = count("cache_read_input_tokens");
        let cache_write = count("cache_creation_input_tokens");
        let computed = text("computed_total_tokens").and_then(|value| parse_count(&value));
        let fresh_input = raw_input
            .saturating_sub(cache_read)
            .saturating_sub(cache_write)
            .max(0);
        let mut unclassified = 0i64;
        if let Some(computed) = computed {
            let named = raw_input.saturating_add(raw_output);
            if computed > named {
                unclassified = computed - named;
            }
        }
        let identifier = match text("id") {
            Some(id) => id,
            None => {
                let seconds = started.map(interval_seconds).unwrap_or(0.0);
                format!("{session_id}#{}", swift_double(seconds))
            }
        };
        let directory = text("directory").or_else(|| text("path"));
        let model = text("model_id")
            .as_deref()
            .and_then(support::model_id)
            .map(str::to_owned)
            .unwrap_or_else(|| "auto".to_owned());
        records.push(AgentUsageRecord {
            timestamp,
            model,
            tally: TokenTally {
                input: fresh_input,
                cache_write,
                cache_read,
                output: raw_output,
                ..Default::default()
            },
            session_id: Some(session_id),
            session_name: None,
            title: None,
            project: directory,
            deduplication_id: Some(format!("zcode:{}:{identifier}", pulse_platform::path_text(file))),
            provider: None,
            unclassified_tokens: unclassified,
            is_aggregate: false,
            is_partial: false,
        });
    }
    records
}

fn table_exists(db: &rusqlite::Connection, table: &str) -> bool {
    let sql = format!("SELECT name FROM sqlite_master WHERE type = 'table' AND name = '{table}'");
    let Ok(mut statement) = db.prepare(&sql) else {
        return false;
    };
    let Ok(mut rows) = statement.query([]) else {
        return false;
    };
    matches!(rows.next(), Ok(Some(_)))
}

fn timestamp_text(text: &str) -> Option<pulse_model::Instant> {
    let value = Value::String(text.to_owned());
    support::timestamp(&value, true)
}

fn parse_count(text: &str) -> Option<i64> {
    text.trim().parse::<i64>().ok().filter(|value| *value >= 0)
}

fn interval_seconds(at: pulse_model::Instant) -> f64 {
    at.timestamp() as f64 + f64::from(at.timestamp_subsec_nanos()) / 1e9
}

fn swift_double(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let text = value.to_string();
    if value.fract() == 0.0 && !text.contains(['.', 'e', 'E']) {
        format!("{text}.0")
    } else {
        text
    }
}

fn column_text(row: &rusqlite::Row<'_>, index: usize) -> Option<String> {
    match row.get_ref(index).ok()? {
        ValueRef::Null => None,
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => Some(swift_double(value)),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            std::str::from_utf8(bytes).ok().map(str::to_owned)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_engine::Instant;
    use std::collections::BTreeMap;

    // EditorLogReadersCatalogTests.standaloneInputs
    #[test]
    fn inputs_paths() {
        let env = pulse_platform::replay::offline("/Users/test".into(), Instant::UNIX_EPOCH);
        assert_eq!(
            inputs(&env, "zcode", &BTreeMap::new()),
            [
                PathBuf::from("/Users/test/.zcode/projects"),
                PathBuf::from("/Users/test/.zcode/cli/db/db.sqlite"),
            ]
        );
    }
}

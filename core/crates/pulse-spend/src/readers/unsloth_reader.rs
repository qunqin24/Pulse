use crate::{Environment, Read, Reader, support};
use pulse_engine::{AgentUsageRecord, TokenTally};
use pulse_platform::Env;
use rusqlite::{Connection, types::ValueRef};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const READER: Reader = Reader {
    clients: &["unsloth"],
    inputs: Some(inputs),
    read,
};

fn inputs(env: &Env, _client: &str, variables: &Environment) -> Vec<PathBuf> {
    let root = match variables.get("UNSLOTH_STUDIO_HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => env.paths.home().join(".unsloth/studio"),
    };
    vec![root.join("studio.db")]
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let mut records = Vec::new();
    for file in support::files(env.files.as_ref(), roots, &[], &["studio.db"], &[]) {
        records.extend(read_file(env, &file));
    }
    Read::from(records)
}

fn read_file(env: &Env, file: &Path) -> Vec<AgentUsageRecord> {
    let Some(db) = support::database(env.files.as_ref(), file) else {
        return Vec::new();
    };
    let mut records = chat(&db);
    records.extend(api(&db));
    records
}

fn text_column(row: &rusqlite::Row<'_>, index: usize) -> Option<String> {
    match row.get_ref(index).ok()? {
        ValueRef::Null => None,
        ValueRef::Text(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => Some(value.to_string()),
        ValueRef::Blob(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
    }
}

fn int_column(row: &rusqlite::Row<'_>, index: usize) -> Option<i64> {
    match row.get_ref(index).ok()? {
        ValueRef::Null | ValueRef::Blob(_) => None,
        ValueRef::Integer(value) => (value >= 0).then_some(value),
        ValueRef::Real(value) => {
            if !value.is_finite() || value < 0. {
                return None;
            }
            let truncated = value.trunc();
            (truncated < i64::MAX as f64).then_some(truncated as i64)
        }
        ValueRef::Text(bytes) => {
            let text = String::from_utf8_lossy(bytes);
            text.trim().parse::<i64>().ok().filter(|value| *value >= 0)
        }
    }
}

fn number_column(row: &rusqlite::Row<'_>, index: usize) -> Option<f64> {
    match row.get_ref(index).ok()? {
        ValueRef::Null | ValueRef::Blob(_) => None,
        ValueRef::Integer(value) => Some(value as f64),
        ValueRef::Real(value) => value.is_finite().then_some(value),
        ValueRef::Text(bytes) => {
            let text = String::from_utf8_lossy(bytes);
            text.trim()
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
        }
    }
}

fn chat(db: &Connection) -> Vec<AgentUsageRecord> {
    let messages = support::columns(db, "chat_messages");
    let threads = support::columns(db, "chat_threads");
    if !["id", "thread_id", "role", "metadata_json", "created_at"]
        .iter()
        .all(|column| messages.contains(*column))
        || !["id", "model_id"]
            .iter()
            .all(|column| threads.contains(*column))
    {
        return Vec::new();
    }

    let sql = "SELECT m.id, m.thread_id, m.metadata_json, m.created_at, t.model_id \
               FROM chat_messages m JOIN chat_threads t ON m.thread_id = t.id \
               WHERE m.role = 'assistant'";
    let mut records = Vec::new();
    let Ok(mut statement) = db.prepare(sql) else {
        return records;
    };
    let Ok(mut rows) = statement.query([]) else {
        return records;
    };
    while let Ok(Some(row)) = rows.next() {
        let Some(message_id_raw) = text_column(row, 0) else {
            continue;
        };
        let Some(message_id) = support::non_blank(&message_id_raw).map(str::to_owned) else {
            continue;
        };
        let Some(created_at) = number_column(row, 3) else {
            continue;
        };
        if created_at <= 0. {
            continue;
        }
        let Some(timestamp) = support::epoch(created_at) else {
            continue;
        };
        let thread = text_column(row, 1);
        let thread_model = text_column(row, 4);
        let Some(metadata_text) = text_column(row, 2) else {
            continue;
        };
        let Ok(root) = serde_json::from_str::<Value>(&metadata_text) else {
            continue;
        };
        if !root.is_object() {
            continue;
        }
        let usage = root.get("contextUsage").filter(|value| value.is_object());
        let details = root
            .get("responseDetails")
            .filter(|value| value.is_object());

        let field_text = |value: Option<&Value>| value.and_then(support::text).map(str::to_owned);
        let model = field_text(details.and_then(|value| value.get("responseModelId")))
            .or_else(|| field_text(usage.and_then(|value| value.get("modelId"))))
            .or_else(|| {
                thread_model
                    .as_deref()
                    .and_then(support::non_blank)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "unknown".into());

        let count = |key: &str| {
            usage
                .and_then(|value| value.get(key))
                .map_or(0, support::clamped_count)
        };
        let prompt = count("promptTokens");
        let completion = count("completionTokens");
        let cache_read = count("cachedTokens").min(prompt);
        let cache_write = count("cacheWriteTokens").min(prompt.saturating_sub(cache_read).max(0));
        let total = count("totalTokens").max(prompt.saturating_add(completion));
        if total <= 0 {
            continue;
        }
        let fresh = total
            .saturating_sub(completion)
            .saturating_sub(cache_read)
            .saturating_sub(cache_write)
            .max(0);
        let tally = TokenTally {
            input: fresh,
            cache_write,
            cache_read,
            output: completion,
            ..Default::default()
        };
        let session_id = thread.unwrap_or_else(|| format!("unsloth:chat:{message_id}"));
        records.push(AgentUsageRecord {
            timestamp,
            model,
            tally,
            session_id: Some(session_id),
            session_name: None,
            title: None,
            project: None,
            deduplication_id: Some(format!("unsloth:chat:{message_id}")),
            provider: None,
            unclassified_tokens: 0,
            is_aggregate: false,
            is_partial: false,
        });
    }
    records
}

fn api(db: &Connection) -> Vec<AgentUsageRecord> {
    let columns = support::columns(db, "api_usage_events");
    if ![
        "id",
        "endpoint",
        "model",
        "prompt_tokens",
        "completion_tokens",
        "total_tokens",
        "created_at",
    ]
    .iter()
    .all(|column| columns.contains(*column))
    {
        return Vec::new();
    }

    let sql = "SELECT id, endpoint, model, prompt_tokens, completion_tokens, total_tokens, \
               created_at FROM api_usage_events";
    let mut records = Vec::new();
    let Ok(mut statement) = db.prepare(sql) else {
        return records;
    };
    let Ok(mut rows) = statement.query([]) else {
        return records;
    };
    while let Ok(Some(row)) = rows.next() {
        let Some(id_raw) = text_column(row, 0) else {
            continue;
        };
        let Some(id) = support::non_blank(&id_raw).map(str::to_owned) else {
            continue;
        };
        let Some(model_raw) = text_column(row, 2) else {
            continue;
        };
        let Some(model) = support::non_blank(&model_raw).map(str::to_owned) else {
            continue;
        };
        let Some(created_at) = number_column(row, 6) else {
            continue;
        };
        if created_at <= 0. {
            continue;
        }
        let Some(timestamp) = support::epoch(created_at) else {
            continue;
        };

        let prompt = int_column(row, 3).unwrap_or_default();
        let completion = int_column(row, 4).unwrap_or_default();
        let total = int_column(row, 5)
            .unwrap_or_default()
            .max(prompt.saturating_add(completion));
        if total <= 0 {
            continue;
        }
        let tally = TokenTally {
            input: total.saturating_sub(completion).max(0),
            output: completion,
            ..Default::default()
        };
        let title =
            text_column(row, 1).and_then(|value| support::non_blank(&value).map(str::to_owned));
        records.push(AgentUsageRecord {
            timestamp,
            model,
            tally,
            session_id: Some("unsloth:api".into()),
            session_name: None,
            title,
            project: None,
            deduplication_id: Some(format!("unsloth:api:{id}")),
            provider: None,
            unclassified_tokens: 0,
            is_aggregate: false,
            is_partial: false,
        });
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    // DatabaseLogReadersTests.catalog / inputs override
    #[test]
    fn inputs_use_environment_override() {
        let env = pulse_platform::replay::offline(
            "/Users/test".into(),
            pulse_engine::Instant::UNIX_EPOCH,
        );
        assert_eq!(
            inputs(&env, "unsloth", &Environment::new()),
            [PathBuf::from("/Users/test/.unsloth/studio/studio.db")]
        );
        let variables = Environment::from([(
            "UNSLOTH_STUDIO_HOME".to_owned(),
            "/tmp/custom-unsloth".to_owned(),
        )]);
        assert_eq!(
            inputs(&env, "unsloth", &variables),
            [PathBuf::from("/tmp/custom-unsloth/studio.db")]
        );
    }
}

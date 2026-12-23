//! Devin Desktop's ACP event captures, with the CLI database as lookup only.
use crate::{
    AgentUsageRecord, Environment, Inputs, Read, Reader, Records, TokenTally,
    support::{self, count, files, json_lines, non_blank, text},
};
use pulse_engine::Instant;
use pulse_platform::Env;
use rusqlite::{Connection, types::ValueRef};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

struct Session {
    id: String,
    model: Option<String>,
    directory: Option<String>,
    has_counted_usage: bool,
}

struct Canonical<'a> {
    input: Option<i64>,
    cache_read: Option<i64>,
    cache_write: Option<i64>,
    output: i64,
    timestamp: Option<Instant>,
    meta: &'a Value,
}

fn inputs(env: &Env, _client: &str, vars: &Environment) -> Vec<PathBuf> {
    let home = env.paths.home();
    let mut roots = vec![
        home.join("Library/Application Support/Devin/User/acp-events"),
        home.join(".config/devin/User/acp-events"),
        home.join(".local/share/devin/cli/sessions.db"),
    ];
    if let Some(value) = vars.get("APPDATA").filter(|value| !value.is_empty()) {
        roots.push(PathBuf::from(value).join("devin/cli/sessions.db"));
    }
    roots
}

fn sql_text(row: &rusqlite::Row<'_>, column: usize) -> Option<String> {
    match row.get_ref(column).ok()? {
        ValueRef::Null => None,
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => Some(value.to_string()),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            Some(String::from_utf8_lossy(bytes).into_owned())
        }
    }
}

fn count_or_zero(value: Option<&Value>) -> Option<i64> {
    match value {
        None | Some(Value::Null) => Some(0),
        Some(value) => count(value),
    }
}

fn counted_session_ids(db: &Connection) -> HashSet<String> {
    let mut ids = HashSet::new();
    let Ok(mut statement) =
        db.prepare("SELECT session_id, chat_message, created_at FROM message_nodes")
    else {
        return ids;
    };
    let Ok(rows) = statement.query_map([], |row| -> rusqlite::Result<_> {
        Ok((
            sql_text(row, 0),
            sql_text(row, 1),
            row.get::<_, i64>(2).unwrap_or(0),
        ))
    }) else {
        return ids;
    };
    let mut seen = HashSet::new();
    let mut accepted_total = 0i64;
    for (session, message, created_at) in rows.flatten() {
        let (Some(session), Some(message)) = (session, message) else {
            continue;
        };
        let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&message) else {
            continue;
        };
        let Some(metadata) = object(root.get("metadata")) else {
            continue;
        };
        let Some(metrics) = object(metadata.get("metrics")) else {
            continue;
        };
        let (Some(input), Some(cache_write), Some(cache_read), Some(output)) = (
            count_or_zero(metrics.get("input_tokens")),
            count_or_zero(metrics.get("cache_creation_tokens")),
            count_or_zero(metrics.get("cache_read_tokens")),
            count_or_zero(metrics.get("output_tokens")),
        ) else {
            continue;
        };
        let tally = TokenTally {
            input,
            cache_write,
            cache_read,
            output,
            ..Default::default()
        };
        if created_at <= 0 {
            continue;
        }
        let message_id = root
            .get("message_id")
            .and_then(Value::as_str)
            .or_else(|| metadata.get("request_id").and_then(Value::as_str));
        if message_id.is_some_and(|id| seen.contains(id)) {
            continue;
        }
        let Some(total) = tally.checked_total() else {
            continue;
        };
        if total == 0 {
            continue;
        }
        let Some(next_total) = accepted_total.checked_add(total) else {
            continue;
        };
        accepted_total = next_total;
        if let Some(message_id) = message_id {
            seen.insert(message_id.to_owned());
        }
        ids.insert(session);
    }
    ids
}

fn sessions(
    fs: &dyn pulse_platform::Files,
    roots: &[PathBuf],
    authoritative: &[PathBuf],
) -> BTreeMap<String, Vec<Session>> {
    let authoritative: HashSet<PathBuf> = authoritative
        .iter()
        .map(|path| fs.canonical(path))
        .collect();
    let mut table: BTreeMap<String, Vec<Session>> = BTreeMap::new();
    for file in files(fs, roots, &[], &["sessions.db"], &[]) {
        let Some(db) = support::database(fs, &file) else {
            continue;
        };
        let counted = if authoritative.contains(&fs.canonical(&file)) {
            counted_session_ids(&db)
        } else {
            HashSet::new()
        };
        collect_sessions(&db, &counted, &mut table);
    }
    table
}

fn collect_sessions(
    db: &Connection,
    counted: &HashSet<String>,
    table: &mut BTreeMap<String, Vec<Session>>,
) {
    let columns = support::columns(db, "sessions");
    if !columns.contains("id") || !columns.contains("title") {
        return;
    }
    let model = if columns.contains("model") {
        "model"
    } else {
        "NULL"
    };
    let directory = if columns.contains("working_directory") {
        "working_directory"
    } else {
        "NULL"
    };
    let sql = format!("SELECT id, title, {model}, {directory} FROM sessions");
    let Ok(mut statement) = db.prepare(&sql) else {
        return;
    };
    let Ok(rows) = statement.query_map([], |row| -> rusqlite::Result<_> {
        Ok((
            sql_text(row, 0),
            sql_text(row, 1),
            sql_text(row, 2),
            sql_text(row, 3),
        ))
    }) else {
        return;
    };
    for (id, title, model, directory) in rows.flatten() {
        let (Some(id), Some(title)) = (id, title.as_deref().and_then(non_blank)) else {
            continue;
        };
        let has_counted_usage = counted.contains(&id);
        table.entry(title.to_owned()).or_default().push(Session {
            id,
            model: model.as_deref().and_then(non_blank).map(str::to_owned),
            directory: directory.as_deref().and_then(non_blank).map(str::to_owned),
            has_counted_usage,
        });
    }
}

fn resolve<'a>(
    title: Option<&str>,
    lookup: &'a BTreeMap<String, Vec<Session>>,
) -> Option<&'a Session> {
    let title = title?;
    let matches = lookup.get(title)?;
    (matches.len() == 1).then(|| matches.first()).flatten()
}

fn flexible(value: Option<&Value>) -> Option<Instant> {
    value.and_then(support::flexible)
}

fn model_name(value: Option<&str>) -> String {
    match value {
        Some(value) if value != "adaptive" => value.to_owned(),
        _ => "unknown".to_owned(),
    }
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned()
}

fn object(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| value.is_object())
}

fn canonical(notification: &Value) -> Option<Canonical<'_>> {
    if notification.get("sessionUpdate").and_then(Value::as_str) != Some("usage_update") {
        return None;
    }
    let meta = object(notification.get("_meta"))?;
    let field = |key: &str| meta.get(key).and_then(count);
    let input = field("cognition.ai/inputTokens");
    let cache_read = field("cognition.ai/cachedReadTokens");
    let cache_write = field("cognition.ai/cachedWriteTokens");
    let output = field("cognition.ai/outputTokens");
    if input.is_none() && cache_read.is_none() && cache_write.is_none() && output.is_none() {
        return None;
    }
    Some(Canonical {
        input,
        cache_read,
        cache_write,
        output: output.unwrap_or(0),
        timestamp: flexible(notification.get("created_at")),
        meta,
    })
}

fn model_hint(notification: &Value, meta: &Value) -> Option<String> {
    notification
        .get("notification_model")
        .and_then(text)
        .or_else(|| meta.get("cognition.ai/model").and_then(text))
        .map(str::to_owned)
}

fn legacy_record(
    notification: &Value,
    index: usize,
    file: &Path,
    title: Option<&str>,
    lookup: &BTreeMap<String, Vec<Session>>,
) -> Option<AgentUsageRecord> {
    let content = object(notification.get("content"));
    let content_metadata = content.and_then(|content| object(content.get("metadata")));
    let metadata = object(notification.get("metadata"));
    let candidates = [
        content_metadata.and_then(|value| object(value.get("metrics"))),
        metadata.and_then(|value| object(value.get("metrics"))),
        object(notification.get("metrics")),
        content_metadata,
        metadata,
    ];
    let keys = [
        "input_tokens",
        "output_tokens",
        "cache_read_tokens",
        "cache_creation_tokens",
    ];
    for usage in candidates.into_iter().flatten() {
        let has_tokens = keys
            .iter()
            .any(|key| usage.get(key).and_then(count).is_some());
        if !has_tokens {
            continue;
        }
        let field = |key: &str| usage.get(key).and_then(count).unwrap_or(0);
        let tally = TokenTally {
            input: field("input_tokens"),
            cache_write: field("cache_creation_tokens"),
            cache_read: field("cache_read_tokens"),
            output: field("output_tokens"),
            ..Default::default()
        };
        if tally.total() <= 0 {
            continue;
        }
        let timestamp = flexible(content_metadata.and_then(|value| value.get("created_at")))
            .or_else(|| flexible(metadata.and_then(|value| value.get("created_at"))))
            .or_else(|| flexible(notification.get("created_at")))
            .or_else(|| flexible(notification.get("timestamp")));
        let Some(timestamp) = timestamp else {
            continue;
        };
        let hinted = content_metadata
            .and_then(|value| value.get("generation_model"))
            .and_then(text)
            .or_else(|| {
                metadata
                    .and_then(|value| value.get("generation_model"))
                    .and_then(text)
            })
            .or_else(|| {
                object(notification.get("_meta"))
                    .and_then(|meta| meta.get("cognition.ai/model"))
                    .and_then(text)
            });
        let resolved = resolve(title, lookup);
        if resolved.is_some_and(|session| session.has_counted_usage) {
            return None;
        }
        let model = model_name(hinted.or_else(|| resolved.and_then(|s| s.model.as_deref())));
        let session_id = resolved.map_or_else(|| stem(file), |session| session.id.clone());
        let project = resolved.and_then(|session| session.directory.clone());
        return Some(AgentUsageRecord {
            timestamp,
            model,
            tally,
            session_id: Some(session_id),
            project,
            deduplication_id: Some(format!("devin-desktop:{}:{}", pulse_platform::path_text(file), index)),
            ..Default::default()
        });
    }
    None
}

fn read_file(
    fs: &dyn pulse_platform::Files,
    file: &Path,
    lookup: &BTreeMap<String, Vec<Session>>,
) -> Vec<AgentUsageRecord> {
    let Some(data) = fs.read(file) else {
        return Vec::new();
    };
    let mut title: Option<String> = None;
    let mut records = Vec::new();
    let mut latest_input: Option<i64> = None;
    let mut latest_read = 0i64;
    let mut latest_write = 0i64;
    let mut summed_output = 0i64;
    let mut model: Option<String> = None;
    let mut timestamp: Option<Instant> = None;

    for (index, line) in json_lines(&data).enumerate() {
        let Some(notification) = object(line.get("notification")) else {
            continue;
        };
        if notification.get("sessionUpdate").and_then(Value::as_str) == Some("session_info_update")
            && let Some(stated) = notification.get("title").and_then(text)
        {
            title = Some(stated.to_owned());
        }
        if let Some(canonical) = canonical(notification) {
            if let Some(input) = canonical.input {
                latest_input = Some(input);
            }
            if let Some(read) = canonical.cache_read {
                latest_read = read;
            }
            if let Some(write) = canonical.cache_write {
                latest_write = write;
            }
            summed_output = summed_output.saturating_add(canonical.output);
            if let Some(hint) = model_hint(notification, canonical.meta) {
                model = Some(hint);
            }
            if let Some(at) = canonical.timestamp {
                timestamp = Some(at);
            }
            continue;
        }
        if let Some(legacy) = legacy_record(notification, index, file, title.as_deref(), lookup) {
            records.push(legacy);
        }
    }

    if let Some(input) = latest_input {
        let fresh = (input - latest_read).max(0);
        let tally = TokenTally {
            input: fresh,
            cache_write: latest_write,
            cache_read: latest_read,
            output: summed_output,
            ..Default::default()
        };
        if let Some(timestamp) = timestamp
            && tally.total() > 0
        {
            let resolved = resolve(title.as_deref(), lookup);
            if resolved.is_some_and(|session| session.has_counted_usage) {
                return records;
            }
            let model_value = model
                .as_deref()
                .or_else(|| resolved.and_then(|session| session.model.as_deref()));
            let session_id = resolved.map_or_else(|| stem(file), |session| session.id.clone());
            let project = resolved.and_then(|session| session.directory.clone());
            records.push(AgentUsageRecord {
                timestamp,
                model: model_name(model_value),
                tally,
                session_id: Some(session_id),
                project,
                deduplication_id: Some(format!("devin-desktop:{}:usage", pulse_platform::path_text(file))),
                is_aggregate: true,
                ..Default::default()
            });
        }
    }
    records
}

pub fn records_with_authoritative(env: &Env, roots: &[PathBuf], authoritative: &[PathBuf]) -> Read {
    let fs = env.files.as_ref();
    let lookup = sessions(fs, roots, authoritative);
    let mut records = Vec::new();
    for file in files(fs, roots, &["ndjson"], &[], &[]) {
        records.extend(read_file(fs, &file, &lookup));
    }
    records.into()
}

fn records(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    records_with_authoritative(env, roots, &[])
}

pub const READER: Reader = Reader {
    clients: &["devin-desktop"],
    inputs: Some(inputs as Inputs),
    read: records as Records,
};

#[cfg(test)]
mod tests {
    use super::*;

    // DatabaseLogReadersTests.devinDesktopNoUsageAndAmbiguity
    #[test]
    fn adaptive_is_not_a_model() {
        assert_eq!(model_name(None), "unknown");
        assert_eq!(model_name(Some("adaptive")), "unknown");
        assert_eq!(model_name(Some("priced")), "priced");
    }

    // DevinSpendReconciliationTests.mirroredSessionCountsOnce, noUsableNativeUsage
    #[test]
    fn counted_sessions_require_dated_positive_usage() -> Result<(), Box<dyn std::error::Error>> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE message_nodes (session_id TEXT, chat_message TEXT, created_at INTEGER);
             INSERT INTO message_nodes VALUES ('shared', '{\"role\":\"assistant\",\"metadata\":{\"metrics\":{\"input_tokens\":100,\"output_tokens\":0}}}', 1789560000);
             INSERT INTO message_nodes VALUES ('shared', '{\"role\":\"assistant\",\"metadata\":{\"metrics\":{\"input_tokens\":100,\"output_tokens\":0}}}', 1789560000);
             INSERT INTO message_nodes VALUES ('zero', '{\"role\":\"assistant\",\"metadata\":{\"metrics\":{\"input_tokens\":0,\"output_tokens\":0}}}', 1789560000);
             INSERT INTO message_nodes VALUES ('undated', '{\"role\":\"assistant\",\"metadata\":{\"metrics\":{\"input_tokens\":100,\"output_tokens\":0}}}', 0);
             INSERT INTO message_nodes VALUES ('invalid', '{\"role\":\"assistant\",\"metadata\":{\"metrics\":{\"input_tokens\":true}}}', 1789560000);",
        )?;
        let counted = counted_session_ids(&db);
        assert!(counted.contains("shared"));
        assert!(!counted.contains("zero"));
        assert!(!counted.contains("undated"));
        assert!(!counted.contains("invalid"));
        Ok(())
    }

    #[test]
    fn inputs_include_app_data_when_present() {
        let env = pulse_platform::replay::offline(PathBuf::from("/home/user"), Instant::UNIX_EPOCH);
        let mut vars = Environment::new();
        let roots = inputs(&env, "devin-desktop", &vars);
        assert_eq!(
            roots,
            [
                PathBuf::from("/home/user/Library/Application Support/Devin/User/acp-events"),
                PathBuf::from("/home/user/.config/devin/User/acp-events"),
                PathBuf::from("/home/user/.local/share/devin/cli/sessions.db"),
            ]
        );
        vars.insert("APPDATA".to_owned(), "/app".to_owned());
        assert_eq!(
            inputs(&env, "devin-desktop", &vars).last(),
            Some(&PathBuf::from("/app/devin/cli/sessions.db"))
        );
    }
}

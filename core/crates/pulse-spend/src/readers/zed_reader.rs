//! Zed's thread database, matching `ZedReader`.
use crate::{AgentUsageRecord, Reader, TokenTally, support::*};
use pulse_engine::Instant;
use pulse_engine::compression::{self, Failure as ZstdFailure, MAGIC};
use pulse_platform::{Env, Files};
use rusqlite::Row;
use rusqlite::types::ValueRef;
use serde_json::{Map, Value};
use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
};

pub const READER: Reader = Reader {
    clients: &["zed"],
    inputs: Some(inputs),
    read,
};

const MAXIMUM_PAYLOAD: usize = 32 * 1024 * 1024;

fn inputs(env: &Env, _client: &str, environment: &crate::Environment) -> Vec<PathBuf> {
    let home = env.paths.home();
    let value = |key: &str| {
        environment
            .get(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let mut roots = vec![
        value("XDG_DATA_HOME")
            .unwrap_or_else(|| home.join(".local/share"))
            .join("zed/threads/threads.db"),
        home.join("Library/Application Support/Zed/threads/threads.db"),
    ];
    if let Some(local) = value("LOCALAPPDATA") {
        roots.push(local.join("Zed/threads/threads.db"));
    }
    roots
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> crate::Read {
    let fs = env.files.as_ref();
    let mut diagnostics = BTreeSet::new();
    let mut records = Vec::new();
    for path in files(fs, roots, &[], &["threads.db"], &[]) {
        records.extend(read_file(fs, &path, &mut diagnostics));
    }
    let notes = diagnostics.into_iter().next().into_iter().collect();
    crate::Read {
        records,
        notes,
        reads_own_log: false,
    }
}

fn read_file(
    fs: &dyn Files,
    path: &Path,
    diagnostics: &mut BTreeSet<&'static str>,
) -> Vec<AgentUsageRecord> {
    let Some(conn) = database(fs, path) else {
        return Vec::new();
    };
    let present = columns(&conn, "threads");
    if present.is_empty() {
        return Vec::new();
    }
    let sql = select_sql(&present);
    let Ok(mut statement) = conn.prepare(&sql) else {
        return Vec::new();
    };
    let Ok(mut rows) = statement.query([]) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    loop {
        let row = match rows.next() {
            Ok(Some(row)) => row,
            _ => break,
        };
        let id = text_column(row, 0);
        let updated_at = text_column(row, 1);
        let data_type = text_column(row, 2).unwrap_or_default();
        let Some(blob) = blob_column(row, 3) else {
            continue;
        };
        let payload = payload(&data_type, &blob, MAXIMUM_PAYLOAD, MAXIMUM_PAYLOAD);
        if let Payload::Unreadable(reason) = &payload {
            diagnostics.insert(*reason);
        }
        let Payload::Json(Value::Object(thread)) = payload else {
            continue;
        };
        let Some(id) = id else {
            continue;
        };
        if thread.get("imported").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(model) = thread.get("model").and_then(Value::as_object) else {
            continue;
        };
        if model.get("provider").and_then(Value::as_str) != Some("zed.dev") {
            continue;
        }
        let Some(name) = model.get("model").and_then(text) else {
            continue;
        };
        let request = usage(thread.get("request_token_usage"));
        let cumulative = single_usage(thread.get("cumulative_token_usage"));
        let tally = if request.total() > 0 {
            request
        } else {
            cumulative
        };
        if tally.total() <= 0 {
            continue;
        }
        let created_at = text_column(row, 4);
        let Some(timestamp) = timestamp(created_at.as_deref(), updated_at.as_deref(), &thread)
        else {
            continue;
        };
        let project = project(
            text_column(row, 5).as_deref(),
            text_column(row, 6).as_deref(),
        );
        records.push(AgentUsageRecord {
            timestamp,
            model: name.to_owned(),
            tally,
            session_id: Some(id.clone()),
            session_name: None,
            title: None,
            project,
            deduplication_id: Some(format!("zed:{id}")),
            provider: None,
            unclassified_tokens: 0,
            is_aggregate: true,
            is_partial: false,
        });
    }
    records
}

fn select_sql(present: &HashSet<String>) -> String {
    let columns = [
        "id",
        "updated_at",
        "data_type",
        "data",
        "created_at",
        "folder_paths",
        "folder_paths_order",
    ];
    let list: Vec<&str> = columns
        .iter()
        .map(|name| {
            if present.contains(*name) {
                *name
            } else {
                "NULL"
            }
        })
        .collect();
    format!("SELECT {} FROM threads", list.join(", "))
}

fn text_column(row: &Row<'_>, index: usize) -> Option<String> {
    sql_value(row, index).and_then(sql_text)
}

fn blob_column(row: &Row<'_>, index: usize) -> Option<Vec<u8>> {
    sql_value(row, index).and_then(sql_blob)
}

fn sql_value<'a>(row: &'a Row<'_>, index: usize) -> Option<ValueRef<'a>> {
    row.get_ref(index).ok()
}

fn sql_text(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Null => None,
        ValueRef::Integer(n) => Some(n.to_string()),
        ValueRef::Real(n) => Some(n.to_string()),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => Some(c_string(bytes)),
    }
}

fn sql_blob(value: ValueRef<'_>) -> Option<Vec<u8>> {
    match value {
        ValueRef::Null => None,
        ValueRef::Blob(bytes) | ValueRef::Text(bytes) => Some(bytes.to_vec()),
        ValueRef::Integer(n) => Some(n.to_string().into_bytes()),
        ValueRef::Real(n) => Some(n.to_string().into_bytes()),
    }
}

fn c_string(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(bytes.get(..end).unwrap_or_default()).into_owned()
}

enum Payload {
    Json(Value),
    Ignored,
    Unreadable(&'static str),
}

fn is_zstd(blob: &[u8]) -> bool {
    blob.starts_with(MAGIC)
}

fn payload(data_type: &str, blob: &[u8], raw_limit: usize, decoded_limit: usize) -> Payload {
    if data_type == "zstd" || is_zstd(blob) {
        return match compression::decode(blob, raw_limit, decoded_limit) {
            Err(ZstdFailure::TooLarge) => {
                Payload::Unreadable("zstd stream exceeded the decoding ceiling")
            }
            Err(ZstdFailure::Corrupt) => Payload::Unreadable("zstd decode failed"),
            Ok(decoded) => match json_document(&decoded.bytes) {
                Some(value) => Payload::Json(value),
                None => Payload::Unreadable("zstd frame decoded but is not a thread"),
            },
        };
    }
    if data_type == "json" && blob.len() <= MAXIMUM_PAYLOAD {
        if let Some(value) = json_document(blob) {
            return Payload::Json(value);
        }
    }
    Payload::Ignored
}

fn json_document(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .filter(|value| value.is_object() || value.is_array())
}

fn timestamp(
    created_at: Option<&str>,
    updated_at_column: Option<&str>,
    thread: &Map<String, Value>,
) -> Option<Instant> {
    for raw in [created_at, updated_at_column].into_iter().flatten() {
        if let Some(date) = flexible(&Value::String(raw.to_owned())) {
            return Some(date);
        }
    }
    thread.get("updated_at").and_then(flexible)
}

fn usage(value: Option<&Value>) -> TokenTally {
    match value {
        Some(Value::Array(entries)) if entries.iter().all(Value::is_object) => entries
            .iter()
            .filter_map(Value::as_object)
            .fold(TokenTally::default(), |total, entry| {
                total + entry_tally(entry)
            }),
        Some(Value::Object(entries)) => entries
            .values()
            .filter_map(Value::as_object)
            .fold(TokenTally::default(), |total, entry| {
                total + entry_tally(entry)
            }),
        _ => TokenTally::default(),
    }
}

fn single_usage(value: Option<&Value>) -> TokenTally {
    value
        .and_then(Value::as_object)
        .map(entry_tally)
        .unwrap_or_default()
}

fn entry_tally(object: &Map<String, Value>) -> TokenTally {
    let count = |key: &str| object.get(key).map(clamped_count).unwrap_or(0);
    let tally = TokenTally {
        input: count("input_tokens"),
        cache_write: count("cache_creation_input_tokens"),
        cache_read: count("cache_read_input_tokens"),
        output: count("output_tokens"),
        ..Default::default()
    };
    if tally.total() > 0 {
        tally
    } else {
        TokenTally::default()
    }
}

fn trim_spaces(s: &str) -> &str {
    s.trim_matches(|c: char| {
        c == '\t'
            || (c.is_whitespace()
                && !matches!(
                    c,
                    '\n' | '\u{000B}' | '\u{000C}' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}'
                ))
    })
}

fn project(paths: Option<&str>, order: Option<&str>) -> Option<String> {
    let paths = paths?;
    let list: Vec<&str> = paths
        .split('\n')
        .map(trim_spaces)
        .filter(|line| !line.is_empty())
        .collect();
    let mut chosen = *list.first()?;
    if let Some(order) = order {
        if let Some(first) = order.split(',').find(|part| !part.is_empty()) {
            if let Ok(index) = trim_spaces(first).parse::<usize>() {
                if let Some(found) = list.get(index) {
                    chosen = found;
                }
            }
        }
    }
    Some(chosen.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    // DatabaseLogReadersTests.zedZstdLimitations
    #[test]
    fn payload_size_limit() {
        let mut oversized = MAGIC.to_vec();
        oversized.extend_from_slice(&[0; 8]);
        assert!(matches!(
            payload("zstd", &oversized, 4, 4),
            Payload::Unreadable(_)
        ));
        assert!(matches!(
            payload("zstd", &oversized, 1 << 20, 1 << 20),
            Payload::Unreadable(_)
        ));
    }
}

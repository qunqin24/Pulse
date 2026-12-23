use crate::support::{
    count, database, files, json, json_lines, text, timestamp, unclassified_remainder,
};
use crate::{AgentUsageRecord, Read, TokenTally};
use pulse_platform::{Env, Files};
use rusqlite::types::ValueRef;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const READER: crate::Reader = crate::Reader {
    clients: &["openclaw"],
    inputs: None,
    read,
};

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let fs = env.files.as_ref();
    let (mut records, sqlite_incomplete) = sqlite_records(fs, roots);
    let (jsonl, jsonl_incomplete) = jsonl_records(fs, roots);
    records.extend(jsonl);
    if sqlite_incomplete || jsonl_incomplete {
        for record in &mut records {
            record.is_partial = true;
        }
    }
    Read::from(records)
}

fn col_text(row: &rusqlite::Row<'_>, column: usize) -> Option<String> {
    match row.get_ref(column) {
        Ok(ValueRef::Text(bytes) | ValueRef::Blob(bytes)) => {
            Some(String::from_utf8_lossy(bytes).into_owned())
        }
        Ok(ValueRef::Integer(value)) => Some(value.to_string()),
        Ok(ValueRef::Real(value)) => Some(value.to_string()),
        _ => None,
    }
}

fn count_text(value: Option<String>) -> i64 {
    value
        .and_then(|text| count(&Value::String(text)))
        .unwrap_or_default()
}

fn sqlite_records(fs: &dyn Files, roots: &[PathBuf]) -> (Vec<AgentUsageRecord>, bool) {
    let databases: Vec<PathBuf> = files(fs, roots, &["sqlite"], &[], &[])
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name == "openclaw-agent.sqlite")
        })
        .collect();

    let mut records = Vec::new();
    let mut incomplete = false;
    for path in databases {
        let Some(db) = database(fs, &path) else {
            continue;
        };
        let metadata = session_metadata(&db);
        let mut carried: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
        let mut output = Vec::new();
        let mut local_incomplete = false;

        let sql = "SELECT session_id, seq, event_json FROM transcript_events \
                   WHERE event_json LIKE '%\"usage\"%' OR event_json LIKE '%\"model_change\"%' \
                   OR event_json LIKE '%model-snapshot%' ORDER BY session_id, seq";
        if let Ok(mut statement) = db.prepare(sql) {
            if let Ok(mut rows) = statement.query([]) {
                loop {
                    let row = match rows.next() {
                        Ok(Some(row)) => row,
                        _ => break,
                    };
                    let (Some(session), Some(json_text)) = (col_text(row, 0), col_text(row, 2))
                    else {
                        continue;
                    };
                    let Some(Value::Object(object)) =
                        serde_json::from_str::<Value>(&json_text).ok()
                    else {
                        continue;
                    };
                    let seq = count_text(col_text(row, 1));
                    let object = Value::Object(object);
                    if let Some(update) = model_bookkeeping(object.as_object()) {
                        carried.insert(session.clone(), update);
                    }
                    let Some(event) = message_event(object.as_object()) else {
                        continue;
                    };
                    let model = event
                        .model
                        .clone()
                        .or_else(|| carried.get(&session).and_then(|c| c.0.clone()))
                        .or_else(|| metadata.get(&session).cloned().flatten())
                        .filter(|model| !model.trim().is_empty());
                    let Some(timestamp) = event.timestamp else {
                        local_incomplete = true;
                        continue;
                    };
                    let Some(model) = model else {
                        local_incomplete = true;
                        continue;
                    };
                    let event_id = event
                        .event_id
                        .clone()
                        .unwrap_or_else(|| format!("seq-{seq}"));
                    output.push(record(Some(session), &event_id, timestamp, &model, &event));
                }
            }
        }
        records.extend(output);
        incomplete |= local_incomplete;
    }
    (records, incomplete)
}

type Metadata = BTreeMap<String, Option<String>>;

fn session_metadata(db: &rusqlite::Connection) -> Metadata {
    let mut map = Metadata::new();
    if let Ok(mut statement) =
        db.prepare("SELECT session_id, model_provider, model FROM session_windows")
    {
        if let Ok(mut rows) = statement.query([]) {
            while let Ok(Some(row)) = rows.next() {
                if let Some(id) = col_text(row, 0) {
                    map.insert(id, col_text(row, 2));
                }
            }
        }
    }
    if map.is_empty() {
        if let Ok(mut statement) =
            db.prepare("SELECT session_id, model_provider, model FROM sessions")
        {
            if let Ok(mut rows) = statement.query([]) {
                while let Ok(Some(row)) = rows.next() {
                    if let Some(id) = col_text(row, 0) {
                        map.insert(id, col_text(row, 2));
                    }
                }
            }
        }
    }
    map
}

fn jsonl_records(fs: &dyn Files, roots: &[PathBuf]) -> (Vec<AgentUsageRecord>, bool) {
    let registry = session_registry(fs, roots);
    let mut records = Vec::new();
    let mut incomplete = false;

    for path in files(fs, roots, &[], &[], &[]) {
        if !is_openclaw_jsonl(&path) {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let session = registry
            .get(name)
            .cloned()
            .unwrap_or_else(|| url_session_id(&path));
        let mut carried: (Option<String>, Option<String>) = (None, None);
        let Some(data) = fs.read(&path) else {
            continue;
        };
        for (index, row) in json_lines(&data).enumerate() {
            if let Some(update) = model_bookkeeping(row.as_object()) {
                carried = update;
            }
            let Some(event) = message_event(row.as_object()) else {
                continue;
            };
            let model = event
                .model
                .clone()
                .or_else(|| carried.0.clone())
                .filter(|model| !model.trim().is_empty());
            let (Some(model), Some(timestamp)) = (model, event.timestamp) else {
                incomplete = true;
                continue;
            };
            let event_id = event
                .event_id
                .clone()
                .unwrap_or_else(|| format!("line-{index}"));
            records.push(record(
                Some(session.clone()),
                &event_id,
                timestamp,
                &model,
                &event,
            ));
        }
    }
    (records, incomplete)
}

fn session_registry(fs: &dyn Files, roots: &[PathBuf]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for path in files(fs, roots, &[], &["sessions.json"], &[]) {
        let Some(Value::Object(root)) = json(fs, &path) else {
            continue;
        };
        for value in root.values() {
            let Some(entry) = value.as_object() else {
                continue;
            };
            let session_id = entry.get("sessionId").and_then(text);
            let session_file = entry.get("sessionFile").and_then(text);
            let (Some(session_id), Some(session_file)) = (session_id, session_file) else {
                continue;
            };
            let file_name = Path::new(session_file)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(session_file);
            map.insert(file_name.to_owned(), session_id.to_owned());
        }
    }
    map
}

fn is_openclaw_jsonl(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if !name.contains(".jsonl") || name.ends_with(".zst") {
        return false;
    }
    let text = pulse_platform::path_text(path);
    if !(text.contains("/sessions/") || text.contains("/session-sqlite-import-archive/")) {
        return false;
    }
    if text.contains("/codex-home/") || text.contains("/cli-auth/") {
        return false;
    }
    true
}

fn url_session_id(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if let Some(index) = name.find(".jsonl") {
        return name[..index].to_owned();
    }
    Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_owned()
}

struct MessageEvent {
    event_id: Option<String>,
    model: Option<String>,
    timestamp: Option<pulse_engine::Instant>,
    tally: TokenTally,
    unclassified: i64,
}

fn opt_text(value: Option<&Value>) -> Option<String> {
    value.and_then(text).map(str::to_owned)
}

fn opt_timestamp(value: Option<&Value>, milliseconds: bool) -> Option<pulse_engine::Instant> {
    value.and_then(|value| timestamp(value, milliseconds))
}

fn message_event(row: Option<&serde_json::Map<String, Value>>) -> Option<MessageEvent> {
    let row = row?;
    if row.get("type").and_then(Value::as_str) != Some("message") {
        return None;
    }
    let message = row.get("message").and_then(Value::as_object)?;
    if message.get("role").and_then(Value::as_str) != Some("assistant") {
        return None;
    }
    if is_artifact(row, message) {
        return None;
    }
    let usage = message.get("usage").and_then(Value::as_object)?;
    let (tally, unclassified) = usage_counts(usage);
    if tally.total() <= 0 && unclassified <= 0 {
        return None;
    }
    Some(MessageEvent {
        event_id: opt_text(row.get("id")),
        model: opt_text(message.get("model")),
        timestamp: opt_timestamp(message.get("timestamp"), true)
            .or_else(|| opt_timestamp(row.get("timestamp"), true)),
        tally,
        unclassified,
    })
}

fn is_artifact(
    row: &serde_json::Map<String, Value>,
    message: &serde_json::Map<String, Value>,
) -> bool {
    if opt_text(row.get("api")).as_deref() == Some("openclaw-transcript") {
        return true;
    }
    if opt_text(message.get("api")).as_deref() == Some("openclaw-transcript") {
        return true;
    }
    let provider = opt_text(message.get("provider")).or_else(|| opt_text(row.get("provider")));
    let model = opt_text(message.get("model")).or_else(|| opt_text(row.get("model")));
    provider.as_deref() == Some("openclaw")
        && matches!(
            model.as_deref(),
            Some("delivery-mirror") | Some("gateway-injected")
        )
}

fn model_bookkeeping(
    row: Option<&serde_json::Map<String, Value>>,
) -> Option<(Option<String>, Option<String>)> {
    let row = row?;
    match row.get("type").and_then(Value::as_str) {
        Some("model_change") => Some((opt_text(row.get("modelId")), opt_text(row.get("provider")))),
        Some("custom") => {
            if row.get("customType").and_then(Value::as_str) != Some("model-snapshot") {
                return None;
            }
            let data = row.get("data").and_then(Value::as_object)?;
            Some((
                opt_text(data.get("modelId")),
                opt_text(data.get("provider")),
            ))
        }
        _ => None,
    }
}

fn usage_counts(usage: &serde_json::Map<String, Value>) -> (TokenTally, i64) {
    let field = |key: &str| usage.get(key).and_then(count);
    let input = field("input");
    let output = field("output");
    let cache_read = field("cacheRead");
    let cache_write = field("cacheWrite");
    let reasoning = field("reasoningTokens").unwrap_or_default();
    let total = field("totalTokens");
    let any_known =
        input.is_some() || output.is_some() || cache_read.is_some() || cache_write.is_some();
    let tally = TokenTally {
        input: input.unwrap_or_default(),
        cache_write: cache_write.unwrap_or_default(),
        cache_read: cache_read.unwrap_or_default(),
        output: output.unwrap_or(reasoning),
        ..Default::default()
    };
    match total {
        None => (tally, 0),
        Some(total) if !any_known => (TokenTally::default(), total),
        Some(total) => {
            let unclassified = unclassified_remainder(Some(total), tally.total());
            (tally, unclassified)
        }
    }
}

fn record(
    session: Option<String>,
    event_id: &str,
    timestamp: pulse_engine::Instant,
    model: &str,
    event: &MessageEvent,
) -> AgentUsageRecord {
    AgentUsageRecord {
        timestamp,
        model: model.to_owned(),
        tally: event.tally.clone(),
        session_id: session,
        deduplication_id: Some(dedup_id(event_id, timestamp, &event.tally)),
        unclassified_tokens: event.unclassified,
        ..Default::default()
    }
}

fn dedup_id(event_id: &str, timestamp: pulse_engine::Instant, tally: &TokenTally) -> String {
    let ms = (timestamp.timestamp() as f64 * 1000.
        + f64::from(timestamp.timestamp_subsec_nanos()) / 1e6)
        .round() as i64;
    format!("openclaw:{event_id}:{ms}:{}:{}", tally.input, tally.output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Environment;
    use pulse_engine::Instant;
    use pulse_platform::replay::offline;

    // SessionLogReadersTests.inputsNameDocumentedRoots,
    // SpendAgentCatalogTests.missingRootYieldsNothing
    #[test]
    fn documented_roots_and_missing_root() {
        let env = offline("/Users/test".into(), Instant::UNIX_EPOCH);
        let roots = crate::inputs(&env, "openclaw", &Environment::new());
        for expected in [
            "/Users/test/.openclaw/agents",
            "/Users/test/.clawdbot",
            "/Users/test/.moltbot",
            "/Users/test/.moldbot",
        ] {
            assert!(roots.contains(&PathBuf::from(expected)));
        }
        let missing = PathBuf::from("/tmp/pulse-catalog-missing");
        let read = (READER.read)(&env, "openclaw", &[missing]);
        assert!(read.records.is_empty() && read.notes.is_empty());
    }
}

use crate::support::{count, files, json, text, timestamp};
use crate::{AgentUsageRecord, Read, TokenTally};
use pulse_platform::{Env, Files};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub const READER: crate::Reader = crate::Reader {
    clients: &["amp"],
    inputs: None,
    read,
};

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let fs = env.files.as_ref();
    let paths: Vec<PathBuf> = files(fs, roots, &["json"], &[], &[])
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("T-"))
        })
        .collect();
    let mut result = Vec::new();
    let mut incomplete = false;
    for path in paths {
        let parsed = thread(fs, &path);
        result.extend(parsed.records);
        incomplete |= parsed.incomplete;
    }
    if incomplete {
        for record in &mut result {
            record.is_partial = true;
        }
    }
    Read::from(result)
}

struct Thread {
    records: Vec<AgentUsageRecord>,
    incomplete: bool,
}

#[derive(Clone)]
struct Call {
    model: String,
    tally: TokenTally,
    message_id: Option<i64>,
}

struct Event {
    timestamp: Option<pulse_engine::Instant>,
    model: String,
    tally: TokenTally,
    to_message_id: Option<i64>,
    from_message_id: Option<i64>,
    index: usize,
}

fn object_array(value: Option<&Value>) -> Vec<&Map<String, Value>> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    if !items.iter().all(Value::is_object) {
        return Vec::new();
    }
    items.iter().filter_map(Value::as_object).collect()
}

fn thread(fs: &dyn Files, path: &Path) -> Thread {
    let empty = Thread {
        records: Vec::new(),
        incomplete: false,
    };
    let Some(Value::Object(root)) = json(fs, path) else {
        return empty;
    };
    let fallback = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    let thread_id = root
        .get("id")
        .and_then(text)
        .map(str::to_owned)
        .unwrap_or_else(|| fallback.to_owned());
    let created = root.get("created").and_then(|value| timestamp(value, true));

    let (message_calls, dropped_messages) = messages(&root);
    let (events, dropped_events) = ledger_events(&root);
    let mut incomplete = dropped_messages || dropped_events;
    let mut consumed = vec![false; events.len()];
    let mut unmatched = Vec::new();

    for call in message_calls {
        let mut matched = false;
        if let Some(id) = call.message_id {
            if let Some(index) = events
                .iter()
                .enumerate()
                .position(|(index, event)| !consumed[index] && event.to_message_id == Some(id))
            {
                consumed[index] = true;
                matched = true;
            }
        }
        if !matched {
            if let Some(index) = events.iter().enumerate().position(|(index, event)| {
                !consumed[index] && event.model == call.model && event.tally == call.tally
            }) {
                consumed[index] = true;
                matched = true;
            }
        }
        if !matched {
            unmatched.push(call);
        }
    }

    let mut records = Vec::new();
    for event in events {
        let Some(timestamp) = event.timestamp.or(created) else {
            incomplete = true;
            continue;
        };
        let suffix = event
            .to_message_id
            .map(|id| id.to_string())
            .or_else(|| event.from_message_id.map(|id| id.to_string()))
            .unwrap_or_else(|| event.index.to_string());
        records.push(AgentUsageRecord {
            timestamp,
            model: event.model,
            tally: event.tally,
            session_id: Some(thread_id.clone()),
            deduplication_id: Some(format!("amp:{thread_id}:event:{suffix}")),
            is_aggregate: event.timestamp.is_none(),
            ..Default::default()
        });
    }

    for call in unmatched {
        let Some(created) = created else {
            incomplete = true;
            continue;
        };
        let suffix = call
            .message_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| "0".into());
        records.push(AgentUsageRecord {
            timestamp: created,
            model: call.model,
            tally: call.tally,
            session_id: Some(thread_id.clone()),
            deduplication_id: Some(format!("amp:{thread_id}:message:{suffix}")),
            is_aggregate: true,
            ..Default::default()
        });
    }
    Thread {
        records,
        incomplete,
    }
}

fn opt_count(value: Option<&Value>) -> Option<i64> {
    value.and_then(count)
}

fn messages(root: &Map<String, Value>) -> (Vec<Call>, bool) {
    let rows = object_array(root.get("messages"));
    let mut calls = Vec::new();
    let mut dropped = false;
    for row in rows {
        if row.get("role").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let Some(usage) = row.get("usage").and_then(Value::as_object) else {
            continue;
        };
        let field = |key: &str| opt_count(usage.get(key)).unwrap_or_default();
        let tally = TokenTally {
            input: field("inputTokens"),
            cache_write: field("cacheCreationInputTokens"),
            cache_read: field("cacheReadInputTokens"),
            output: field("outputTokens"),
            ..Default::default()
        };
        if tally.total() <= 0 {
            continue;
        }
        let Some(model) = usage.get("model").and_then(text) else {
            dropped = true;
            continue;
        };
        calls.push(Call {
            model: model.to_owned(),
            tally,
            message_id: opt_count(row.get("messageId")),
        });
    }
    (calls, dropped)
}

fn ledger_events(root: &Map<String, Value>) -> (Vec<Event>, bool) {
    let ledger = root.get("usageLedger").and_then(Value::as_object);
    let rows = object_array(ledger.and_then(|ledger| ledger.get("events")));
    let mut events = Vec::new();
    let mut dropped = false;
    for (index, row) in rows.into_iter().enumerate() {
        let tokens = row.get("tokens").and_then(Value::as_object);
        let field = |key: &str| {
            tokens
                .and_then(|tokens| tokens.get(key))
                .and_then(count)
                .unwrap_or_default()
        };
        let tally = TokenTally {
            input: field("input"),
            cache_write: field("cacheCreationInputTokens"),
            cache_read: field("cacheReadInputTokens"),
            output: field("output"),
            ..Default::default()
        };
        if tally.total() <= 0 {
            continue;
        }
        let Some(model) = row.get("model").and_then(text) else {
            dropped = true;
            continue;
        };
        events.push(Event {
            timestamp: row
                .get("timestamp")
                .and_then(|value| timestamp(value, false)),
            model: model.to_owned(),
            tally,
            to_message_id: opt_count(row.get("toMessageId")),
            from_message_id: opt_count(row.get("fromMessageId")),
            index,
        });
    }
    (events, dropped)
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
    fn documented_root_and_missing_root() {
        let env = offline("/Users/test".into(), Instant::UNIX_EPOCH);
        assert_eq!(
            crate::inputs(&env, "amp", &Environment::new()).first(),
            Some(&PathBuf::from("/Users/test/.local/share/amp/threads"))
        );
        let missing = PathBuf::from("/tmp/pulse-catalog-missing");
        let read = (READER.read)(&env, "amp", &[missing]);
        assert!(read.records.is_empty() && read.notes.is_empty());
    }
}

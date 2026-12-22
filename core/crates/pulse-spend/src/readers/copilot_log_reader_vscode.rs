//! VS Code's Copilot chat-session logs.
//!
//! `<workspaceStorage>/<hash>/chatSessions/<uuid>.jsonl` is an append/patch
//! log: early lines carry or append requests, later lines fill in a streamed
//! response at a nested path. Requests are reconstructed in order first. Only
//! Copilot's own requests count; prompt tokens stay unclassified because they
//! still include the cached prefix, and thinking tokens fold into output.
use super::copilot_log_reader::{milliseconds, value_count, value_text};
use crate::{AgentUsageRecord, TokenTally, support};
use pulse_platform::Files;
use serde_json::{Map, Value};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use url::Url;

pub(super) fn records(fs: &dyn Files, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let files = support::files(fs, roots, &["jsonl"], &[], &[]);
    let mut records = Vec::new();
    for file in files {
        if file
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            != Some("chatSessions")
        {
            continue;
        }
        records.extend(records_from(fs, &file));
    }
    records
}

fn records_from(fs: &dyn Files, file: &Path) -> Vec<AgentUsageRecord> {
    let session = file
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned();
    let workspace = workspace(fs, file);
    let data = fs.read(file).unwrap_or_default();
    let rows: Vec<Value> = support::json_lines(&data).collect();
    let requests = reconstruct(rows);

    let mut records = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    for request in &requests {
        let Some(mut built) = record(request, &session, workspace.as_deref()) else {
            continue;
        };
        built.deduplication_id = unique_id(built.deduplication_id.take(), &mut used);
        records.push(built);
    }
    records
}

fn unique_id(base: Option<String>, used: &mut HashSet<String>) -> Option<String> {
    let base = base?;
    if used.insert(base.clone()) {
        return Some(base);
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base}#{suffix}");
        if used.insert(candidate.clone()) {
            return Some(candidate);
        }
        suffix = suffix.saturating_add(1);
        if suffix == usize::MAX {
            return None;
        }
    }
}

fn record(request: &Value, session: &str, workspace: Option<&str>) -> Option<AgentUsageRecord> {
    let metadata = request
        .get("result")
        .and_then(Value::as_object)
        .and_then(|result| result.get("metadata"))
        .and_then(Value::as_object);
    let resolved = value_text(metadata.and_then(|metadata| metadata.get("resolvedModel")));
    let model_id = value_text(request.get("modelId"));

    if resolved.is_none()
        && !model_id
            .as_deref()
            .is_some_and(|id| id.starts_with("copilot/"))
    {
        return None;
    }
    let model = resolved
        .or_else(|| stripped(model_id.as_deref()))
        .unwrap_or_else(|| "auto".to_owned());

    let prompt = value_count(request.get("promptTokens"))
        .or_else(|| value_count(metadata.and_then(|metadata| metadata.get("promptTokens"))))
        .unwrap_or(0);
    let completion = value_count(request.get("completionTokens"))
        .or_else(|| value_count(metadata.and_then(|metadata| metadata.get("outputTokens"))))
        .unwrap_or(0);
    let thinking = thinking_tokens(metadata);

    let timestamp = request
        .get("timestamp")
        .and_then(|value| support::timestamp(value, true))
        .or_else(|| {
            metadata
                .and_then(|metadata| metadata.get("timestamp"))
                .and_then(|value| support::timestamp(value, true))
        })?;

    let tally = TokenTally {
        output: completion.saturating_add(thinking),
        ..Default::default()
    };
    if tally.total() <= 0 && prompt <= 0 {
        return None;
    }

    support::structured(AgentUsageRecord {
        timestamp,
        model,
        tally,
        session_id: Some(session.to_owned()),
        session_name: Some(session.to_owned()),
        title: None,
        project: workspace.map(str::to_owned),
        deduplication_id: Some(format!(
            "copilot-vscode:{session}:{}",
            milliseconds(timestamp)
        )),
        provider: None,
        unclassified_tokens: prompt,
        is_aggregate: false,
        is_partial: false,
    })
}

fn stripped(model_id: Option<&str>) -> Option<String> {
    let tail = model_id?.strip_prefix("copilot/")?;
    if tail.is_empty() {
        None
    } else {
        Some(tail.to_owned())
    }
}

fn thinking_tokens(metadata: Option<&Map<String, Value>>) -> i64 {
    let Some(rounds) = metadata
        .and_then(|metadata| metadata.get("toolCallRounds"))
        .and_then(Value::as_array)
    else {
        return 0;
    };
    let mut total = 0i64;
    for round in rounds {
        let Some(round) = round.as_object() else {
            continue;
        };
        let Some(thinking) = round.get("thinking").and_then(Value::as_object) else {
            continue;
        };
        let tokens = thinking.get("tokens").and_then(support::count).unwrap_or(0);
        total = total.saturating_add(tokens);
    }
    total
}

fn workspace(fs: &dyn Files, file: &Path) -> Option<String> {
    let hash_directory = file.parent()?.parent()?;
    let object = support::json(fs, &hash_directory.join("workspace.json"))?;
    let object = object.as_object()?;
    let uri = object
        .get("folder")
        .and_then(support::text)
        .map(str::to_owned)
        .or_else(|| {
            object
                .get("workspace")
                .and_then(support::text)
                .map(str::to_owned)
        })?;
    Some(workspace_path(&uri))
}

fn workspace_path(uri: &str) -> String {
    if let Ok(url) = Url::parse(uri) {
        if url.scheme() == "file" {
            let host = url.host_str().unwrap_or("");
            if host.is_empty() || host == "localhost" {
                return percent_decode(url.path());
            }
        }
    }
    uri.to_owned()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while let Some(&byte) = bytes.get(index) {
        if byte == b'%' {
            if let (Some(&high), Some(&low)) = (bytes.get(index + 1), bytes.get(index + 2)) {
                if let (Some(high), Some(low)) = (hex(high), hex(low)) {
                    out.push(high * 16 + low);
                    index += 3;
                    continue;
                }
            }
        }
        out.push(byte);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn reconstruct(rows: Vec<Value>) -> Vec<Value> {
    let mut requests: Vec<Value> = Vec::new();
    for row in rows {
        let Some(kind) = row.get("kind").and_then(support::count) else {
            continue;
        };
        match kind {
            0 => {
                let appended = row
                    .get("v")
                    .and_then(Value::as_object)
                    .and_then(|value| value.get("requests"))
                    .and_then(Value::as_array);
                if let Some(appended) = appended {
                    requests.extend(appended.iter().cloned());
                }
            }
            1 => {
                let Some(path) = row.get("k").and_then(Value::as_array) else {
                    continue;
                };
                if path.len() < 2 {
                    continue;
                }
                if path.first().and_then(Value::as_str) != Some("requests") {
                    continue;
                }
                let Some(index) = path
                    .get(1)
                    .and_then(support::count)
                    .and_then(|value| usize::try_from(value).ok())
                else {
                    continue;
                };
                if index >= requests.len() {
                    continue;
                }
                let value = row.get("v").cloned().unwrap_or(Value::Null);
                if path.len() == 2 {
                    if let Some(slot) = requests.get_mut(index) {
                        *slot = value;
                    }
                } else if let Some(rest) = path.get(2..) {
                    if let Some(entry) = requests.get_mut(index) {
                        mutate(entry, rest, value);
                    }
                }
            }
            2 => {
                let Some(path) = row.get("k").and_then(Value::as_array) else {
                    continue;
                };
                if path.len() != 1 {
                    continue;
                }
                if path.first().and_then(Value::as_str) != Some("requests") {
                    continue;
                }
                let Some(appended) = row.get("v").and_then(Value::as_array) else {
                    continue;
                };
                requests.extend(appended.iter().cloned());
            }
            _ => {}
        }
    }
    requests
        .into_iter()
        .filter(|request| request.is_object())
        .collect()
}

fn mutate(container: &mut Value, path: &[Value], value: Value) {
    let Some((head, rest)) = path.split_first() else {
        *container = value;
        return;
    };
    match container {
        Value::Array(array) => {
            let Some(index) = support::count(head) else {
                return;
            };
            let Ok(index) = usize::try_from(index) else {
                return;
            };
            if index >= array.len() {
                return;
            }
            let Some(slot) = array.get_mut(index) else {
                return;
            };
            if rest.is_empty() {
                *slot = value;
            } else {
                mutate(slot, rest, value);
            }
        }
        Value::Object(dictionary) => {
            let Some(key) = head.as_str() else {
                return;
            };
            if rest.is_empty() {
                dictionary.insert(key.to_owned(), value);
                return;
            }
            let child = match dictionary.get(key) {
                Some(existing) => existing.clone(),
                None => {
                    if rest.first().and_then(support::count).is_some() {
                        Value::Array(Vec::new())
                    } else {
                        Value::Object(Map::new())
                    }
                }
            };
            let mut writable = child;
            mutate(&mut writable, rest, value);
            dictionary.insert(key.to_owned(), writable);
        }
        _ => {}
    }
}

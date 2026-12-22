use crate::support;
use pulse_engine::{AgentUsageRecord, TokenTally};
use pulse_platform::Env;
use serde_json::{Map, Value};
use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
};

pub const READER: crate::Reader = crate::Reader {
    clients: &["gemini"],
    inputs: None,
    read: read_roots,
};

fn read_roots(env: &Env, _client: &str, roots: &[PathBuf]) -> crate::Read {
    records(env.files.as_ref(), roots).into()
}

#[derive(Clone, Copy)]
enum Shape {
    Session,
    Headless,
}

struct Decoded {
    tally: TokenTally,
    unclassified: i64,
}

fn records(fs: &dyn pulse_platform::Files, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let mut records = Vec::new();
    let mut incomplete = false;
    for file in support::files(fs, roots, &["json", "jsonl"], &[], &[]) {
        let parsed = if file.extension().and_then(|s| s.to_str()) == Some("jsonl") {
            headless(fs, &file)
        } else if file
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with("session-"))
            || is_chat_path(&file)
        {
            session(fs, &file)
        } else {
            continue;
        };
        records.extend(parsed.0);
        incomplete |= parsed.1;
    }
    if incomplete {
        for record in &mut records {
            record.is_partial = true;
        }
    }
    records
}

fn is_chat_path(url: &Path) -> bool {
    let mut components: Vec<String> = Vec::new();
    for component in url.components() {
        match component {
            Component::RootDir => components.push("/".into()),
            Component::Normal(s) => components.push(s.to_string_lossy().into_owned()),
            Component::CurDir => components.push(".".into()),
            Component::ParentDir => components.push("..".into()),
            Component::Prefix(p) => components.push(p.as_os_str().to_string_lossy().into_owned()),
        }
    }
    let Some(chats) = components.iter().rposition(|c| c == "chats") else {
        return false;
    };
    if chats < 2 {
        return false;
    }
    components.get(chats - 2).is_some_and(|s| s == "tmp")
        && components.get(chats - 1).is_some_and(|s| !s.is_empty())
}

fn stem(url: &Path) -> String {
    url.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned()
}

fn session(fs: &dyn pulse_platform::Files, url: &Path) -> (Vec<AgentUsageRecord>, bool) {
    let Some(root) = support::json(fs, url).and_then(|v| v.as_object().cloned()) else {
        return (Vec::new(), false);
    };
    let fallback_id = stem(url);
    let session_id = root
        .get("sessionId")
        .and_then(support::text)
        .or_else(|| root.get("session_id").and_then(support::text))
        .map(str::to_owned)
        .unwrap_or(fallback_id);
    let messages: Vec<Map<String, Value>> = root
        .get("messages")
        .and_then(Value::as_array)
        .filter(|items| items.iter().all(Value::is_object))
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_object().cloned())
                .collect()
        })
        .unwrap_or_default();

    let mut records = Vec::new();
    let mut incomplete = false;
    for message in messages {
        if message.get("type").and_then(Value::as_str) != Some("gemini") {
            continue;
        }
        let Some(tokens) = message.get("tokens").and_then(Value::as_object) else {
            continue;
        };
        let usage = decode(tokens, Shape::Session, false);
        if usage.tally.total() <= 0 && usage.unclassified <= 0 {
            continue;
        }
        let Some(model) = message.get("model").and_then(support::text) else {
            incomplete = true;
            continue;
        };
        let at = message
            .get("timestamp")
            .and_then(|v| support::timestamp(v, false))
            .or_else(|| {
                message
                    .get("created_at")
                    .and_then(|v| support::timestamp(v, false))
            });
        let Some(at) = at else {
            incomplete = true;
            continue;
        };
        let id = message.get("id").and_then(support::text);
        records.push(AgentUsageRecord {
            timestamp: at,
            model: model.to_owned(),
            tally: usage.tally,
            session_id: Some(session_id.clone()),
            deduplication_id: id.map(|id| format!("gemini:session:{session_id}:{id}")),
            unclassified_tokens: usage.unclassified,
            ..Default::default()
        });
    }
    (records, incomplete)
}

fn submit(
    records: &mut Vec<AgentUsageRecord>,
    index_by_id: &mut HashMap<String, usize>,
    record: AgentUsageRecord,
    id: Option<&str>,
) {
    if let Some(id) = id {
        if let Some(existing) = index_by_id.get(id).copied() {
            if let Some(slot) = records.get_mut(existing) {
                *slot = record;
            }
            return;
        }
        index_by_id.insert(id.to_owned(), records.len());
    }
    records.push(record);
}

fn headless(fs: &dyn pulse_platform::Files, url: &Path) -> (Vec<AgentUsageRecord>, bool) {
    let data = fs.read(url).unwrap_or_default();
    let rows: Vec<Value> = support::json_lines(&data).collect();
    let file_stem = stem(url);
    let mut current_model: Option<String> = None;
    let mut current_session: Option<String> = None;
    let mut records = Vec::new();
    let mut index_by_id: HashMap<String, usize> = HashMap::new();
    let mut incomplete = false;

    for (line, row) in rows.iter().enumerate() {
        let Some(object) = row.as_object() else {
            continue;
        };
        if object.get("type").and_then(Value::as_str) == Some("init") {
            if let Some(model) = object.get("model").and_then(support::text) {
                current_model = Some(model.to_owned());
            }
            if let Some(session) = object
                .get("session_id")
                .and_then(support::text)
                .or_else(|| object.get("sessionId").and_then(support::text))
            {
                current_session = Some(session.to_owned());
            }
            continue;
        }
        let session_id = object
            .get("session_id")
            .and_then(support::text)
            .or_else(|| object.get("sessionId").and_then(support::text))
            .map(str::to_owned)
            .or_else(|| current_session.clone())
            .unwrap_or_else(|| file_stem.clone());
        let line_id = object.get("id").and_then(support::text).map(str::to_owned);
        let line_time = object
            .get("timestamp")
            .and_then(|v| support::timestamp(v, false))
            .or_else(|| {
                object
                    .get("created_at")
                    .and_then(|v| support::timestamp(v, false))
            });

        if let Some(tokens) = object.get("tokens").and_then(Value::as_object) {
            let usage = decode(tokens, Shape::Headless, true);
            if usage.tally.total() <= 0 && usage.unclassified <= 0 {
                continue;
            }
            let model = object
                .get("model")
                .and_then(support::text)
                .map(str::to_owned)
                .or_else(|| current_model.clone());
            let (Some(model), Some(at)) = (model, line_time) else {
                incomplete = true;
                continue;
            };
            let dedup = line_id
                .as_ref()
                .map(|id| format!("gemini:line:{id}"))
                .unwrap_or_else(|| format!("gemini:headless:{file_stem}:{line}"));
            submit(
                &mut records,
                &mut index_by_id,
                AgentUsageRecord {
                    timestamp: at,
                    model,
                    tally: usage.tally,
                    session_id: Some(session_id),
                    deduplication_id: Some(dedup),
                    unclassified_tokens: usage.unclassified,
                    ..Default::default()
                },
                line_id.as_deref(),
            );
            continue;
        }

        let mut stats = object.get("stats").and_then(Value::as_object);
        if stats.is_none() {
            stats = object
                .get("result")
                .and_then(Value::as_object)
                .and_then(|result| result.get("stats"))
                .and_then(Value::as_object);
        }
        let Some(stats) = stats else {
            continue;
        };

        let models = stats
            .get("models")
            .and_then(Value::as_object)
            .filter(|models| models.values().all(Value::is_object));
        if let Some(models) = models {
            for (model, entry) in models {
                let Some(entry) = entry.as_object() else {
                    continue;
                };
                let counts = entry
                    .get("tokens")
                    .and_then(Value::as_object)
                    .unwrap_or(entry);
                let usage = decode(counts, Shape::Headless, false);
                if usage.tally.total() <= 0 && usage.unclassified <= 0 {
                    continue;
                }
                let at = entry
                    .get("timestamp")
                    .and_then(|v| support::timestamp(v, false))
                    .or(line_time);
                let Some(at) = at else {
                    incomplete = true;
                    continue;
                };
                let id = line_id.as_ref().map(|id| format!("{id}:{model}"));
                let dedup = id
                    .as_ref()
                    .map(|id| format!("gemini:line:{id}"))
                    .unwrap_or_else(|| format!("gemini:headless:{file_stem}:{line}:{model}"));
                submit(
                    &mut records,
                    &mut index_by_id,
                    AgentUsageRecord {
                        timestamp: at,
                        model: model.clone(),
                        tally: usage.tally,
                        session_id: Some(session_id.clone()),
                        deduplication_id: Some(dedup),
                        unclassified_tokens: usage.unclassified,
                        ..Default::default()
                    },
                    id.as_deref(),
                );
            }
        } else {
            let usage = decode(stats, Shape::Headless, false);
            if usage.tally.total() <= 0 && usage.unclassified <= 0 {
                continue;
            }
            let model = stats
                .get("model")
                .and_then(support::text)
                .map(str::to_owned)
                .or_else(|| current_model.clone());
            let at = stats
                .get("timestamp")
                .and_then(|v| support::timestamp(v, false))
                .or(line_time);
            let (Some(model), Some(at)) = (model, at) else {
                incomplete = true;
                continue;
            };
            let dedup = line_id
                .as_ref()
                .map(|id| format!("gemini:line:{id}"))
                .unwrap_or_else(|| format!("gemini:headless:{file_stem}:{line}"));
            submit(
                &mut records,
                &mut index_by_id,
                AgentUsageRecord {
                    timestamp: at,
                    model,
                    tally: usage.tally,
                    session_id: Some(session_id),
                    deduplication_id: Some(dedup),
                    unclassified_tokens: usage.unclassified,
                    ..Default::default()
                },
                line_id.as_deref(),
            );
        }
    }
    (records, incomplete)
}

fn first<'a>(
    object: &'a Map<String, Value>,
    keys: &[&'a str],
) -> (Option<&'a Value>, Option<&'a str>) {
    for key in keys {
        if let Some(value) = object.get(*key) {
            return (Some(value), Some(key));
        }
    }
    (None, None)
}

fn count(value: Option<&Value>) -> Option<i64> {
    value.and_then(support::count)
}

fn decode(object: &Map<String, Value>, shape: Shape, token_wrapper: bool) -> Decoded {
    let (input, input_key) = first(
        object,
        &[
            "input",
            "prompt",
            "input_tokens",
            "prompt_tokens",
            "promptTokenCount",
        ],
    );
    let (output, _) = first(
        object,
        &[
            "output",
            "candidates",
            "output_tokens",
            "completion_tokens",
            "candidatesTokenCount",
        ],
    );
    let (cached, _) = first(
        object,
        &["cached", "cached_tokens", "cachedContentTokenCount"],
    );
    let (reasoning, _) = first(object, &["thoughts", "reasoning", "thoughts_tokens"]);
    let (tool, _) = first(object, &["tool", "tool_tokens"]);
    let (total, _) = first(object, &["total", "totalTokenCount", "total_tokens"]);

    let input_count = count(input).unwrap_or(0);
    let output_count = count(output).unwrap_or(0);
    let cached_count = count(cached).unwrap_or(0);
    let reasoning_count = count(reasoning).unwrap_or(0);
    let tool_count = count(tool).unwrap_or(0);
    let total_count = count(total);

    let any_kind = input.is_some()
        || output.is_some()
        || cached.is_some()
        || reasoning.is_some()
        || tool.is_some();
    if !any_kind {
        return Decoded {
            tally: TokenTally::default(),
            unclassified: total_count.unwrap_or(0),
        };
    }

    let output_bucket = output_count.saturating_add(reasoning_count);
    match shape {
        Shape::Session => {
            let raw = input_count.saturating_add(tool_count);
            let fresh = if let Some(total_count) = total_count {
                let with_outputs = raw
                    .saturating_add(output_count)
                    .saturating_add(reasoning_count);
                let with_cache = with_outputs.saturating_add(cached_count);
                let cache_inclusive = total_count == with_outputs && total_count != with_cache;
                if cache_inclusive {
                    raw.saturating_sub(cached_count).max(0)
                } else {
                    raw
                }
            } else {
                let prompt_style = input_key.is_some_and(|key| key != "input");
                if prompt_style {
                    raw.saturating_sub(cached_count).max(0)
                } else {
                    raw
                }
            };
            Decoded {
                tally: TokenTally {
                    input: fresh,
                    cache_write: 0,
                    cache_read: cached_count,
                    output: output_bucket,
                    ..Default::default()
                },
                unclassified: 0,
            }
        }
        Shape::Headless => {
            let cache_inclusive = token_wrapper || input_key.is_some_and(|key| key != "input");
            let fresh = (if cache_inclusive {
                input_count.saturating_sub(cached_count).max(0)
            } else {
                input_count
            })
            .saturating_add(tool_count);
            let mut unclassified = 0;
            if let Some(total_count) = total_count {
                if reasoning.is_none() && tool.is_none() {
                    let gross = if cache_inclusive {
                        input_count
                    } else {
                        input_count.saturating_add(cached_count)
                    };
                    unclassified = total_count
                        .saturating_sub(gross)
                        .saturating_sub(output_count)
                        .max(0);
                }
            }
            Decoded {
                tally: TokenTally {
                    input: fresh,
                    cache_write: 0,
                    cache_read: cached_count,
                    output: output_bucket,
                    ..Default::default()
                },
                unclassified,
            }
        }
    }
}

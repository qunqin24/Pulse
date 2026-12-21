//! Jcode's sessions and their append-only journals.
use crate::{Read, support};
use pulse_engine::{AgentUsageRecord, TokenTally};
use pulse_platform::Env;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub const READER: crate::Reader = crate::Reader {
    clients: &["jcode"],
    inputs: None,
    read,
};

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(support::text)
}

fn count(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(support::count)
}

fn lines(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    data.split(|&b| b == b'\n').filter(|line| !line.is_empty())
}

fn parse_line(line: &[u8]) -> Option<Value> {
    serde_json::from_slice::<Value>(line)
        .ok()
        .filter(Value::is_object)
}

pub enum CacheShape {
    AnthropicDisjoint,
    OpenAIContained,
    Ambiguous,
}

pub fn cache_shape(usage: &Map<String, Value>) -> CacheShape {
    if usage.contains_key("cache_creation_input_tokens") {
        return CacheShape::AnthropicDisjoint;
    }
    if [
        "prompt_tokens_details",
        "promptTokensDetails",
        "input_tokens_details",
        "inputTokensDetails",
    ]
    .iter()
    .any(|key| usage.contains_key(*key))
    {
        return CacheShape::OpenAIContained;
    }
    CacheShape::Ambiguous
}

fn stem(file: &Path) -> String {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.strip_suffix(".json")
        .map(str::to_owned)
        .unwrap_or(name)
}

pub fn records(env: &Env, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let mut records = Vec::new();
    let files: Vec<_> = support::files(env.files.as_ref(), roots, &["json", "jsonl"], &[], &[])
        .into_iter()
        .filter(|file| {
            file.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| name.starts_with("session_"))
        })
        .collect();

    for file in files {
        if file.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(session_data) = env.files.read(&file) else {
            continue;
        };
        let Some(session) = serde_json::from_slice::<Value>(&session_data)
            .ok()
            .filter(Value::is_object)
        else {
            continue;
        };

        let session_id = text(&session, "id")
            .map(str::to_owned)
            .unwrap_or_else(|| stem(&file));
        let workspace = text(&session, "working_dir").map(str::to_owned);
        let session_model = text(&session, "model").map(str::to_owned);
        let provider = text(&session, "provider_key").map(str::to_owned);

        let mut messages: Vec<(Map<String, Value>, Option<String>)> = Vec::new();
        if let Some(rows) = session.get("messages").and_then(Value::as_array)
            && rows.iter().all(Value::is_object)
        {
            for row in rows {
                if let Some(map) = row.as_object() {
                    messages.push((map.clone(), session_model.clone()));
                }
            }
        }

        let mut journal_model = session_model.clone();
        let journal = file
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .join(format!("{}.journal.jsonl", stem(&file)));
        if let Some(data) = env.files.read(&journal) {
            for line in lines(&data) {
                let Some(entry) = parse_line(line) else {
                    continue;
                };
                if let Some(meta) = entry.get("meta").and_then(Value::as_object) {
                    if let Some(model) = meta.get("model").and_then(support::text) {
                        journal_model = Some(model.to_owned());
                    }
                }
                if let Some(appended) = entry.get("append_messages").and_then(Value::as_array)
                    && appended.iter().all(Value::is_object)
                {
                    for message in appended {
                        if let Some(map) = message.as_object() {
                            messages.push((map.clone(), journal_model.clone()));
                        }
                    }
                }
            }
        }

        for (message, model) in messages {
            let message_value = Value::Object(message);
            let Some(usage) = message_value.get("token_usage").and_then(Value::as_object) else {
                continue;
            };
            let Some(timestamp) = message_value
                .get("timestamp")
                .and_then(|v| support::event_time(v, false))
            else {
                continue;
            };
            let usage_value = Value::Object(usage.clone());
            let reported_input = count(&usage_value, "input_tokens").unwrap_or(0);
            let cache_read = count(&usage_value, "cache_read_input_tokens").unwrap_or(0);
            let cache_write = count(&usage_value, "cache_creation_input_tokens").unwrap_or(0);
            let reported_output = count(&usage_value, "output_tokens").unwrap_or(0);
            let reasoning = count(&usage_value, "reasoning_output_tokens").unwrap_or(0);
            let output = support::output(reported_output, reasoning, support::Reasoning::Unknown);

            let mut unclassified = 0;
            let mut is_partial = reasoning > 0;
            let tally = match cache_shape(usage) {
                CacheShape::AnthropicDisjoint => TokenTally {
                    input: reported_input,
                    cache_write,
                    cache_read,
                    output,
                    ..Default::default()
                },
                CacheShape::OpenAIContained => TokenTally {
                    input: reported_input
                        .saturating_sub(cache_read.min(reported_input))
                        .max(0),
                    cache_write,
                    cache_read,
                    output,
                    ..Default::default()
                },
                CacheShape::Ambiguous => {
                    if cache_read > 0 {
                        unclassified = reported_input;
                        is_partial = true;
                        TokenTally {
                            output,
                            ..Default::default()
                        }
                    } else {
                        TokenTally {
                            input: reported_input,
                            output,
                            ..Default::default()
                        }
                    }
                }
            };

            let model_value = model.or_else(|| session_model.clone());
            let name = message_value
                .get("id")
                .and_then(support::text)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    let seconds = timestamp.timestamp() as f64
                        + f64::from(timestamp.timestamp_subsec_nanos()) / 1e9;
                    format!(
                        "{session_id}:{seconds:?}:{}:{reported_input}:{cache_write}:{cache_read}:{reported_output}",
                        model_value.clone().unwrap_or_default()
                    )
                });
            let record = AgentUsageRecord {
                timestamp,
                model: model_value.unwrap_or_default(),
                tally,
                session_id: Some(session_id.clone()),
                session_name: provider.clone(),
                title: None,
                project: workspace.clone(),
                deduplication_id: Some(format!("jcode:{session_id}:{name}")),
                provider: None,
                unclassified_tokens: unclassified,
                is_aggregate: false,
                is_partial,
            };
            if let Some(record) = support::structured(record) {
                records.push(record);
            }
        }
    }
    records
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    records(env, roots).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // StructuredLogReadersTests.jcodeCacheShapeIsSchemaDriven
    #[test]
    fn cache_shapes() {
        let empty = Map::new();
        let anthropic = json!({"cache_creation_input_tokens": 0});
        let openai = json!({"prompt_tokens_details": {"cached_tokens": 30}});
        let ambiguous = json!({"cache_read_input_tokens": 30});
        for (usage, expected) in [
            (&anthropic, "anthropic"),
            (&openai, "openai"),
            (&ambiguous, "ambiguous"),
        ] {
            let shape = cache_shape(usage.as_object().unwrap_or(&empty));
            let actual = match shape {
                CacheShape::AnthropicDisjoint => "anthropic",
                CacheShape::OpenAIContained => "openai",
                CacheShape::Ambiguous => "ambiguous",
            };
            assert_eq!(actual, expected);
        }
    }
}

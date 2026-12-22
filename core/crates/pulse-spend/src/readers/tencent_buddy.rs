use crate::{AgentUsageRecord, Environment, Read, TokenTally, support};
use chrono::TimeZone;
use pulse_platform::Env;
use rusqlite::types::ValueRef;
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

pub const READER: crate::Reader = crate::Reader {
    clients: &["codebuddy", "workbuddy"],
    inputs: Some(inputs),
    read: records,
};

fn inputs(env: &Env, client: &str, _vars: &Environment) -> Vec<PathBuf> {
    let home = env.paths.home();
    match client {
        "codebuddy" => vec![home.join(".codebuddy")],
        "workbuddy" => vec![home.join(".workbuddy"), home.join(".workbuddy-ai")],
        _ => Vec::new(),
    }
}

fn records(env: &Env, client: &str, roots: &[PathBuf]) -> Read {
    let files = support::files(
        env.files.as_ref(),
        roots,
        &["jsonl", "log"],
        &["workbuddy.db"],
        &["binaries"],
    );

    let is_jsonl = |path: &Path| path.extension().and_then(|s| s.to_str()) == Some("jsonl");

    let mut transcript = Vec::new();
    for file in files.iter().filter(|file| is_jsonl(file)) {
        transcript.extend(jsonl(env, client, file));
    }

    let mut fallback = Vec::new();
    for file in files.iter().filter(|file| !is_jsonl(file)) {
        let read = if file.extension().and_then(|s| s.to_str()) == Some("log") {
            extension_log(env, client, file, !transcript.is_empty())
        } else {
            sqlite(env, client, file)
        };
        if !transcript.is_empty() && !read.is_empty() {
            let mut partial = transcript.clone();
            for record in &mut partial {
                record.is_partial = true;
            }
            partial.sort_by_key(|record| record.timestamp);
            return partial.into();
        }
        fallback.extend(read);
    }
    if !transcript.is_empty() {
        transcript.sort_by_key(|record| record.timestamp);
        return transcript.into();
    }
    fallback.sort_by_key(|record| record.timestamp);
    fallback.into()
}

fn jsonl(env: &Env, client: &str, file: &Path) -> Vec<AgentUsageRecord> {
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned();
    let mut identified: HashMap<String, AgentUsageRecord> = HashMap::new();
    let mut unidentified = Vec::new();
    let Some(data) = env.files.read(file) else {
        return Vec::new();
    };
    for row in support::json_lines(&data) {
        let Some(timestamp) = row
            .get("timestamp")
            .and_then(|value| support::timestamp(value, true))
        else {
            continue;
        };
        let kind = row.get("type").and_then(support::text);
        let role = row.get("role").and_then(support::text);
        if !((kind == Some("message") && role == Some("assistant"))
            || kind == Some("function_call"))
        {
            continue;
        }
        if let Some(status) = row.get("status").and_then(support::text) {
            if status != "completed" {
                continue;
            }
        }
        let message = row.get("message").filter(|v| v.is_object());
        let provider = row.get("providerData").filter(|v| v.is_object());
        let usage = message
            .and_then(|message| message.get("usage"))
            .filter(|v| v.is_object())
            .or_else(|| {
                provider
                    .and_then(|provider| provider.get("usage"))
                    .filter(|v| v.is_object())
            })
            .or_else(|| {
                provider
                    .and_then(|provider| provider.get("rawUsage"))
                    .filter(|v| v.is_object())
            });
        let Some(usage) = usage else {
            continue;
        };
        let parts = transcript_usage(usage);
        if parts.tally.total() <= 0 && parts.unclassified <= 0 {
            continue;
        }
        let session = row
            .get("sessionId")
            .and_then(support::text)
            .map(str::to_owned)
            .unwrap_or_else(|| stem.clone());
        let model = provider
            .and_then(|provider| provider.get("model"))
            .and_then(support::text)
            .or_else(|| {
                provider
                    .and_then(|provider| provider.get("requestModelId"))
                    .and_then(support::text)
            })
            .or_else(|| {
                message
                    .and_then(|message| message.get("model"))
                    .and_then(support::text)
            })
            .and_then(support::model_id)
            .map(str::to_owned)
            .unwrap_or_else(|| client.to_owned());
        let identity = provider
            .and_then(|provider| provider.get("messageId"))
            .and_then(support::text)
            .or_else(|| {
                provider
                    .and_then(|provider| provider.get("traceId"))
                    .and_then(support::text)
            })
            .or_else(|| row.get("id").and_then(support::text))
            .map(str::to_owned);
        let project = row.get("cwd").and_then(support::text).map(str::to_owned);
        let deduplication_id = identity.map(|id| format!("{client}:{session}:{id}"));
        let record = AgentUsageRecord {
            timestamp,
            model,
            tally: parts.tally,
            session_id: Some(session),
            session_name: None,
            title: None,
            project,
            deduplication_id: deduplication_id.clone(),
            provider: None,
            unclassified_tokens: parts.unclassified,
            is_aggregate: false,
            is_partial: false,
        };
        if let Some(key) = deduplication_id {
            if let Some(existing) = identified.get(&key) {
                if record_total(existing) >= record_total(&record) {
                    continue;
                }
            }
            identified.insert(key, record);
        } else {
            unidentified.push(record);
        }
    }
    identified.into_values().chain(unidentified).collect()
}

fn transcript_usage(usage: &Value) -> support::UsageParts {
    let count = |keys: &[&str]| support::first_count(usage, keys);
    support::Counts {
        input: count(&["input_tokens", "inputTokens", "prompt_tokens"]),
        output: count(&["output_tokens", "outputTokens", "completion_tokens"]),
        cache_read: count(&[
            "cache_read_input_tokens",
            "cacheReadInputTokens",
            "cacheTokens",
            "prompt_cache_hit_tokens",
            "cached_tokens",
        ]),
        cache_write: count(&[
            "cache_creation_input_tokens",
            "cacheCreationInputTokens",
            "cachedWriteTokens",
            "prompt_cache_write_tokens",
        ]),
        reasoning: count(&[
            "completion_thinking_tokens",
            "completionThinkingTokens",
            "reasoningTokens",
        ]),
        total: count(&["total_tokens", "totalTokens"]),
        exclusive_input: count(&["cachedMissTokens", "cacheMissTokens"]),
    }
    .combine(true)
}

fn extension_log(env: &Env, client: &str, file: &Path, first_only: bool) -> Vec<AgentUsageRecord> {
    let workspace = file
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.split("__").next())
        .and_then(support::non_blank)
        .map(str::to_owned);
    let mut models: HashMap<String, String> = HashMap::new();
    let mut records = Vec::new();
    let Some(data) = env.files.read(file) else {
        return records;
    };
    for line in data.split(|&byte| byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        let Ok(raw) = std::str::from_utf8(line) else {
            continue;
        };
        if !(raw.contains("[CraftInvokableAgent]") || raw.contains("[AgentReporter]")) {
            continue;
        }
        let Some(timestamp) = support::naive_timestamp(raw).and_then(naive_local) else {
            continue;
        };
        if let Some((agent, model)) = prepared(raw) {
            models.insert(agent, model);
            continue;
        }
        let Some((agent, usage)) = reported(raw) else {
            continue;
        };
        let parts = extension_usage(&usage);
        if parts.tally.total() <= 0 && parts.unclassified <= 0 {
            continue;
        }
        let model = models
            .get(&agent)
            .and_then(|model| support::model_id(model))
            .map(str::to_owned)
            .unwrap_or_else(|| client.to_owned());
        records.push(AgentUsageRecord {
            timestamp,
            model,
            tally: parts.tally,
            session_id: Some(agent),
            session_name: None,
            title: None,
            project: workspace.clone(),
            deduplication_id: None,
            provider: None,
            unclassified_tokens: parts.unclassified,
            is_aggregate: false,
            is_partial: false,
        });
        if first_only {
            return records;
        }
    }
    records
}

fn extension_usage(usage: &Value) -> support::UsageParts {
    let count = |keys: &[&str]| support::first_count(usage, keys);
    support::Counts {
        input: count(&["inputTokens", "prompt_tokens"]),
        output: count(&["outputTokens", "output_tokens"]),
        cache_read: count(&["cacheTokens", "cachedReadTokens", "cache_read_input_tokens"]),
        cache_write: count(&[
            "cachedWriteTokens",
            "cacheCreationTokens",
            "cache_creation_input_tokens",
        ]),
        reasoning: count(&["reasoningTokens", "completionThinkingTokens"]),
        total: count(&["totalTokens", "total_tokens"]),
        exclusive_input: count(&["cachedMissTokens", "cacheMissTokens"]),
    }
    .combine(true)
}

fn prepared(line: &str) -> Option<(String, String)> {
    let marker = line.find("[CraftInvokableAgent]")?;
    let after = marker + "[CraftInvokableAgent]".len();
    let agent = bracketed(line, after)?;
    let label = line.get(after..)?.find("Model prepared:")?;
    let rest = line.get(after + label + "Model prepared:".len()..)?;
    let open = rest.rfind('(')?;
    let close = rest.rfind(')')?;
    if open >= close {
        return None;
    }
    let model = rest.get(open + 1..close)?.trim_matches(char::is_whitespace);
    if model.is_empty() {
        return None;
    }
    Some((agent, model.to_owned()))
}

fn reported(line: &str) -> Option<(String, Value)> {
    let marker = line.find("[AgentReporter]")?;
    let after = marker + "[AgentReporter]".len();
    let agent = bracketed(line, after)?;
    let tail = line.get(after..)?;
    let usage_marker = tail.find("usage:")?;
    let rest = tail.get(usage_marker + "usage:".len()..)?;
    let usage = support::brace_object(rest)?;
    Some((agent, usage))
}

fn bracketed(line: &str, from: usize) -> Option<String> {
    let tail = line.get(from..)?;
    let open = from + tail.find('[')?;
    let after_open = open + 1;
    let content = line.get(after_open..)?;
    let close = after_open + content.find(']')?;
    let value = line.get(after_open..close)?;
    support::non_blank(value).map(str::to_owned)
}

fn sqlite(env: &Env, client: &str, file: &Path) -> Vec<AgentUsageRecord> {
    if client != "workbuddy" {
        return Vec::new();
    }
    let Some(db) = support::database(env.files.as_ref(), file) else {
        return Vec::new();
    };
    let mut sessions: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    if let Ok(mut statement) = db.prepare("SELECT id, cwd, model FROM sessions") {
        if let Ok(mut rows) = statement.query([]) {
            while let Ok(Some(row)) = rows.next() {
                let Some(id) = column_text(row, 0) else {
                    continue;
                };
                let cwd = column_text(row, 1);
                let model = column_text(row, 2);
                sessions.insert(id, (cwd, model));
            }
        }
    }
    let mut records = Vec::new();
    let Ok(mut statement) = db.prepare("SELECT session_id, used, updated_at FROM session_usage")
    else {
        return records;
    };
    let Ok(mut rows) = statement.query([]) else {
        return records;
    };
    while let Ok(Some(row)) = rows.next() {
        let Some(session_id) = column_text(row, 0) else {
            continue;
        };
        let Some(used) = column_text(row, 1)
            .and_then(|text| parse_count(&text))
            .filter(|used| *used > 0)
        else {
            continue;
        };
        let Some(updated) = column_text(row, 2)
            .and_then(|text| parse_count(&text))
            .filter(|updated| *updated > 0)
        else {
            continue;
        };
        let Some(timestamp) = support::auto_epoch(updated) else {
            continue;
        };
        let session = sessions.get(&session_id);
        let model = session
            .and_then(|(_, model)| model.as_deref())
            .and_then(support::model_id)
            .map(str::to_owned)
            .unwrap_or_else(|| "auto".to_owned());
        let project = session
            .and_then(|(cwd, _)| cwd.as_deref())
            .and_then(support::non_blank)
            .map(str::to_owned);
        records.push(AgentUsageRecord {
            timestamp,
            model,
            tally: TokenTally::default(),
            session_id: Some(session_id.clone()),
            session_name: None,
            title: None,
            project,
            deduplication_id: Some(format!("workbuddy:{session_id}:{updated}")),
            provider: None,
            unclassified_tokens: used,
            is_aggregate: true,
            is_partial: false,
        });
    }
    records
}

fn naive_local(naive: chrono::NaiveDateTime) -> Option<pulse_model::Instant> {
    chrono::Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|local| local.with_timezone(&chrono::Utc))
}

fn parse_count(text: &str) -> Option<i64> {
    text.trim().parse::<i64>().ok().filter(|value| *value >= 0)
}

fn record_total(record: &AgentUsageRecord) -> i64 {
    record
        .tally
        .total()
        .saturating_add(record.unclassified_tokens)
}

fn column_text(row: &rusqlite::Row<'_>, index: usize) -> Option<String> {
    match row.get_ref(index).ok()? {
        ValueRef::Null => None,
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => {
            let text = value.to_string();
            if value.is_finite() && value.fract() == 0.0 && !text.contains(['.', 'e', 'E']) {
                Some(format!("{text}.0"))
            } else {
                Some(text)
            }
        }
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
        let vars = BTreeMap::new();
        assert_eq!(
            inputs(&env, "codebuddy", &vars),
            [PathBuf::from("/Users/test/.codebuddy")]
        );
        assert_eq!(
            inputs(&env, "workbuddy", &vars),
            [
                PathBuf::from("/Users/test/.workbuddy"),
                PathBuf::from("/Users/test/.workbuddy-ai"),
            ]
        );
    }
}

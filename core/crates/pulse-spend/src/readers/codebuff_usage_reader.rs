use crate::{AgentUsageRecord, Read, Reader, TokenTally, support::*};
use pulse_engine::Instant;
use pulse_platform::{Env, Files};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

pub const READER: Reader = Reader {
    clients: &["codebuff"],
    inputs: None,
    read,
};

const INPUT_ALIASES: &[&str] = &[
    "inputTokens",
    "input_tokens",
    "promptTokens",
    "prompt_tokens",
];
const OUTPUT_ALIASES: &[&str] = &[
    "outputTokens",
    "output_tokens",
    "completionTokens",
    "completion_tokens",
];
const CACHE_READ_ALIASES: &[&str] = &[
    "cacheReadInputTokens",
    "cache_read_input_tokens",
    "cachedTokensCreated",
    "cached_tokens_created",
];
const CACHE_WRITE_ALIASES: &[&str] = &[
    "cacheCreationInputTokens",
    "cache_creation_input_tokens",
    "cacheCreationTokens",
    "cache_creation_tokens",
];

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    Read::from(records(env.files.as_ref(), roots))
}

fn records(fs: &dyn Files, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let mut records = Vec::new();
    for file in files(fs, roots, &[], &["chat-messages.json"], &[]) {
        let Some(data) = fs.read(&file) else {
            continue;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&data) else {
            continue;
        };
        let Some(messages) = array_of_objects(&value) else {
            continue;
        };
        let location = location(&file);
        let session_id = format!("{}/{}/{}", location.0, location.1, location.2);

        for (index, message) in messages.iter().enumerate() {
            if !is_assistant(message) {
                continue;
            }
            let sources = usage_sources(message);
            if sources.is_empty() {
                continue;
            }

            let read = cache_read(&sources);
            let tally = TokenTally {
                input: (merged(&sources, INPUT_ALIASES) - read).max(0),
                cache_write: merged(&sources, CACHE_WRITE_ALIASES),
                cache_read: read,
                output: merged(&sources, OUTPUT_ALIASES),
                ..Default::default()
            };
            if tally.total() <= 0 {
                continue;
            }

            let Some(model) = model(message, &sources) else {
                continue;
            };
            let Some(timestamp) = message_timestamp(message, &location.2) else {
                continue;
            };

            let identity = match text_field(message, "id") {
                Some(id) => id,
                None => format!(
                    "{}:{}:{}:{}:{}:{}:{}:{}",
                    session_id,
                    index,
                    swift_double(timestamp_seconds(timestamp)),
                    model,
                    tally.input,
                    tally.cache_write,
                    tally.cache_read,
                    tally.output
                ),
            };

            let candidate = AgentUsageRecord {
                timestamp,
                model,
                tally,
                session_id: Some(session_id.clone()),
                session_name: Some(location.2.clone()),
                deduplication_id: Some(format!("codebuff:{session_id}:{identity}")),
                ..Default::default()
            };
            if let Some(record) = structured(candidate) {
                records.push(record);
            }
        }
    }
    records
}

fn array_of_objects(value: &Value) -> Option<&Vec<Value>> {
    value
        .as_array()
        .filter(|items| items.iter().all(Value::is_object))
}

fn text_field(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(text).map(str::to_owned)
}

/// Whether a row is the assistant's own. `variant` is the newer marker and
/// `role` the older one; either is enough.
fn is_assistant(message: &Value) -> bool {
    [text_field(message, "variant"), text_field(message, "role")]
        .into_iter()
        .flatten()
        .map(|marker| marker.to_lowercase())
        .any(|marker| marker == "ai" || marker == "agent" || marker == "assistant")
}

/// Every usage object the message carries, highest priority first.
fn usage_sources(message: &Value) -> Vec<&Value> {
    let mut sources = Vec::new();
    let Some(metadata) = message.get("metadata").filter(|v| v.is_object()) else {
        return sources;
    };
    if let Some(usage) = metadata.get("usage").filter(|v| v.is_object()) {
        sources.push(usage);
    }
    if let Some(usage) = metadata
        .get("codebuff")
        .filter(|v| v.is_object())
        .and_then(|codebuff| codebuff.get("usage"))
        .filter(|v| v.is_object())
    {
        sources.push(usage);
    }
    let main_agent = metadata
        .get("runState")
        .filter(|v| v.is_object())
        .and_then(|state| state.get("sessionState"))
        .filter(|v| v.is_object())
        .and_then(|state| state.get("mainAgentState"))
        .filter(|v| v.is_object());
    if let Some(history) = main_agent
        .and_then(|agent| agent.get("messageHistory"))
        .and_then(array_of_objects)
    {
        for row in history.iter().rev() {
            let Some(providers) = row.get("providerOptions").filter(|v| v.is_object()) else {
                continue;
            };
            if let Some(usage) = providers.get("usage").filter(|v| v.is_object()) {
                sources.push(usage);
            }
            if let Some(usage) = providers
                .get("codebuff")
                .filter(|v| v.is_object())
                .and_then(|codebuff| codebuff.get("usage"))
                .filter(|v| v.is_object())
            {
                sources.push(usage);
            }
        }
    }
    sources
}

/// Cache-read tokens, including the two nested detail spellings.
fn cache_read(sources: &[&Value]) -> i64 {
    let flat = merged(sources, CACHE_READ_ALIASES);
    if flat > 0 {
        return flat;
    }
    for source in sources {
        for key in ["promptTokensDetails", "prompt_tokens_details"] {
            let Some(details) = source.get(key).filter(|v| v.is_object()) else {
                continue;
            };
            if let Some(value) = details.get("cachedTokens").and_then(count) {
                return value;
            }
            if let Some(value) = details.get("cached_tokens").and_then(count) {
                return value;
            }
        }
    }
    0
}

/// `metadata.model` → the last history row's `providerOptions.codebuff.model`
/// → the usage object's own `model`.
fn model(message: &Value, sources: &[&Value]) -> Option<String> {
    if let Some(metadata) = message.get("metadata").filter(|v| v.is_object()) {
        if let Some(named) = text_field(metadata, "model") {
            return Some(named);
        }
        let main_agent = metadata
            .get("runState")
            .filter(|v| v.is_object())
            .and_then(|state| state.get("sessionState"))
            .filter(|v| v.is_object())
            .and_then(|state| state.get("mainAgentState"))
            .filter(|v| v.is_object());
        if let Some(history) = main_agent
            .and_then(|agent| agent.get("messageHistory"))
            .and_then(array_of_objects)
        {
            for row in history.iter().rev() {
                if let Some(name) = row
                    .get("providerOptions")
                    .filter(|v| v.is_object())
                    .and_then(|options| options.get("codebuff"))
                    .filter(|v| v.is_object())
                    .and_then(|codebuff| codebuff.get("model"))
                    .and_then(text)
                {
                    return Some(name.to_owned());
                }
            }
        }
    }
    for source in sources {
        if let Some(name) = source.get("model").and_then(text) {
            return Some(name.to_owned());
        }
    }
    None
}

/// Message shape: the message's own timestamp, else its `createdAt`, else
/// the metadata's, else the chat id restored to ISO 8601.
fn message_timestamp(message: &Value, chat_id: &str) -> Option<Instant> {
    if let Some(value) = message.get("timestamp").and_then(|v| event_time(v, false)) {
        return Some(value);
    }
    if let Some(value) = message.get("createdAt").and_then(|v| event_time(v, false)) {
        return Some(value);
    }
    if let Some(value) = message
        .get("metadata")
        .and_then(|metadata| metadata.get("timestamp"))
        .and_then(|v| event_time(v, false))
    {
        return Some(value);
    }
    iso_from_chat_id(chat_id)
}

/// Channel, project and chat id from `…/projects/<project>/chats/<chatId>/`.
fn location(file: &Path) -> (String, String, String) {
    let file = &standardized(file);
    let parts = path_components(file);
    let chat_id = file
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned();
    if let Some(index) = parts.iter().rposition(|part| part == "projects") {
        if index > 0 && index + 1 < parts.len() {
            return (
                parts.get(index - 1).cloned().unwrap_or_default(),
                parts.get(index + 1).cloned().unwrap_or_default(),
                chat_id,
            );
        }
    }
    // A tree that was renamed or moved: the directory above `chats` is the
    // project, and the config directory above it names the channel.
    let chats = file.parent().and_then(|p| p.parent());
    let channel = chats
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned();
    let project = chats
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned();
    (channel, project, chat_id)
}

fn standardized(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() {
                    result.push("..");
                }
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

fn path_components(path: &Path) -> Vec<String> {
    let raw = pulse_platform::path_text(path);
    let mut parts = Vec::new();
    if raw.starts_with('/') {
        parts.push("/".to_owned());
    }
    parts.extend(
        raw.split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_owned),
    );
    parts
}

fn timestamp_seconds(at: Instant) -> f64 {
    at.timestamp() as f64 + f64::from(at.timestamp_subsec_nanos()) / 1e9
}

/// Swift's `String(describing: Double)` keeps a `.0` on whole values.
fn swift_double(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{value:.1}")
    } else {
        format!("{value}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::MemoryFiles;

    #[test]
    fn merges_spelling_variants_and_keeps_path_identity() {
        let mut store = MemoryFiles::default();
        let root = PathBuf::from("/home/user/.config/manicode");
        let chat_id = "2024-01-02T03-04-05.000Z";
        let file = root.join(format!("projects/ring/chats/{chat_id}/chat-messages.json"));
        store.0.insert(
            file.clone(),
            (
                br#"[
                    {"id":"m1","role":"assistant","timestamp":"2024-01-02T03:04:06Z",
                     "metadata":{"model":"claude-sonnet","usage":{
                        "input_tokens":100,"output_tokens":20,
                        "cache_read_input_tokens":30,
                        "promptTokensDetails":{"cachedTokens":0}}}},
                    {"id":"u1","role":"user","content":"hi"}
                ]"#
                .to_vec(),
                Instant::UNIX_EPOCH,
            ),
        );
        let records = records(&store, &[root]);
        assert_eq!(records.len(), 1);
        let record = &records[0];
        assert_eq!(record.model, "claude-sonnet");
        assert_eq!(
            record.tally,
            TokenTally {
                input: 70,
                cache_write: 0,
                cache_read: 30,
                output: 20,
                ..Default::default()
            }
        );
        assert_eq!(
            record.session_id.as_deref(),
            Some(&format!("manicode/ring/{chat_id}")[..])
        );
        assert_eq!(
            record.deduplication_id.as_deref(),
            Some(&format!("codebuff:manicode/ring/{chat_id}:m1")[..])
        );
    }
}

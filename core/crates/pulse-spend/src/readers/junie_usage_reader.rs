//! JetBrains Junie's event stream, matching `JunieUsageReader`.
use crate::{AgentUsageRecord, Reader, TokenTally, support::*};
use chrono::NaiveDateTime;
use pulse_engine::Instant;
use pulse_platform::{Clock, Env};
use serde_json::{Map, Value};
use std::path::PathBuf;

pub const READER: Reader = Reader {
    clients: &["junie"],
    inputs: None,
    read,
};

const INPUT_ALIASES: &[&str] = &["inputTokens", "input"];
const OUTPUT_ALIASES: &[&str] = &["outputTokens", "output"];
const CACHE_READ_ALIASES: &[&str] = &["cacheInputTokens", "cacheReadInputTokens", "cacheRead"];
const CACHE_WRITE_ALIASES: &[&str] = &[
    "cacheCreateTokens",
    "cacheCreationInputTokens",
    "cacheWrite",
];
const REASONING_ALIASES: &[&str] = &["reasoningTokens", "reasoningOutputTokens", "thinkingTokens"];

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> crate::Read {
    let fs = env.files.as_ref();
    let mut records = Vec::new();
    for file in files(fs, roots, &[], &["events.jsonl"], &[]) {
        let session_id = file
            .parent()
            .and_then(|dir| dir.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_owned();
        let session_start = session_id_time(env.clock.as_ref(), &session_id);
        let Some(data) = fs.read(&file) else {
            continue;
        };
        for row in json_lines(&data) {
            let Some(event) = row.get("event").and_then(Value::as_object) else {
                continue;
            };
            let Some(agent_event) = event.get("agentEvent").and_then(Value::as_object) else {
                continue;
            };
            if agent_event.get("kind").and_then(text) != Some("LlmResponseMetadataEvent") {
                continue;
            }
            let Some(usages) = object_array(agent_event.get("modelUsage")) else {
                continue;
            };
            let end = row
                .get("timestampMs")
                .and_then(|value| event_time(value, true));
            let agent_name = agent_event
                .get("agent")
                .and_then(Value::as_object)
                .and_then(|agent| {
                    agent
                        .get("name")
                        .and_then(text)
                        .or_else(|| agent.get("id").and_then(text))
                })
                .map(str::to_owned);
            for (index, entry) in usages.into_iter().enumerate() {
                let Some(model) = entry.get("model").and_then(text) else {
                    continue;
                };
                let latency = entry.get("time").and_then(count).unwrap_or(0);
                let Some(timestamp) = event_time_instant(end, latency, session_start) else {
                    continue;
                };
                let reasoning = merged(entry, REASONING_ALIASES);
                let tally = TokenTally {
                    input: merged(entry, INPUT_ALIASES),
                    cache_write: merged(entry, CACHE_WRITE_ALIASES),
                    cache_read: merged(entry, CACHE_READ_ALIASES),
                    output: output(merged(entry, OUTPUT_ALIASES), reasoning, Reasoning::Unknown),
                    ..Default::default()
                };
                let seconds = timestamp.timestamp() as f64
                    + f64::from(timestamp.timestamp_subsec_nanos()) / 1_000_000_000.0;
                let identity = format!(
                    "{}:{}:{}:{}:{}:{}:{}:{}:{}",
                    session_id,
                    swift_double(seconds),
                    model,
                    tally.input,
                    tally.cache_write,
                    tally.cache_read,
                    tally.output,
                    entry.get("cost").and_then(count).unwrap_or(0),
                    index
                );
                let record = AgentUsageRecord {
                    timestamp,
                    model: model.to_owned(),
                    tally,
                    session_id: Some(session_id.clone()),
                    session_name: agent_name.clone(),
                    title: None,
                    project: None,
                    deduplication_id: Some(format!("junie:{identity}")),
                    provider: None,
                    unclassified_tokens: 0,
                    is_aggregate: false,
                    is_partial: reasoning > 0,
                };
                if let Some(record) = structured(record) {
                    records.push(record);
                }
            }
        }
    }
    crate::Read::from(records)
}

fn object_array(value: Option<&Value>) -> Option<Vec<&Map<String, Value>>> {
    let items = value?.as_array()?;
    items.iter().map(Value::as_object).collect()
}

fn merged(entry: &Map<String, Value>, aliases: &[&str]) -> i64 {
    for alias in aliases {
        if let Some(value) = entry.get(*alias).and_then(count) {
            if value > 0 {
                return value;
            }
        }
    }
    0
}

fn swift_double(value: f64) -> String {
    format!("{value:?}")
}

fn event_time(value: &Value, milliseconds: bool) -> Option<Instant> {
    timestamp(value, milliseconds).filter(|at| *at > Instant::UNIX_EPOCH)
}

fn event_time_instant(
    end: Option<Instant>,
    latency: i64,
    fallback: Option<Instant>,
) -> Option<Instant> {
    let Some(end) = end else {
        return fallback;
    };
    if latency <= 0 {
        return Some(end);
    }
    let Some(start) = chrono::TimeDelta::try_milliseconds(latency)
        .and_then(|delta| end.checked_sub_signed(delta))
    else {
        return Some(end);
    };
    if start > Instant::UNIX_EPOCH {
        Some(start)
    } else {
        Some(end)
    }
}

fn session_id_time(clock: &dyn Clock, id: &str) -> Option<Instant> {
    let marker = id.find("session-")?;
    let rest = id.get(marker + "session-".len()..)?;
    let stamp: String = rest.chars().take(13).collect();
    let naive = NaiveDateTime::parse_from_str(&stamp, "%y%m%d-%H%M%S").ok()?;
    clock.local_instant(naive)
}

#[cfg(test)]
mod tests {
    use super::*;

    // StructuredLogReadersTests.junieZeroTimeFallback
    #[test]
    fn event_time_fallbacks() {
        let one = crate::support::epoch(1.0).unwrap_or(Instant::UNIX_EPOCH);
        assert_eq!(event_time_instant(Some(one), 5_000, None), Some(one));
        let end = crate::support::epoch(1_700_000_010.0).unwrap_or(Instant::UNIX_EPOCH);
        assert_eq!(
            event_time_instant(Some(end), 2_000, None),
            crate::support::epoch(1_700_000_008.0)
        );
        assert_eq!(event_time_instant(None, 1_000, Some(one)), Some(one));
        let env = pulse_platform::replay::offline(PathBuf::from("/home/user"), Instant::UNIX_EPOCH);
        let clock = env.clock.as_ref();
        assert_eq!(
            session_id_time(clock, "session-240102-030405"),
            crate::support::iso("2024-01-02T03:04:05Z")
        );
        assert!(session_id_time(clock, "no-stamp").is_none());
    }
}

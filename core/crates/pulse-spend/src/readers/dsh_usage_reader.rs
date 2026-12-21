//! DeepSeek Harness (`dsh`) transcripts.
use crate::readers::dsh_zstd_decoder::{
    self as decoder, Failure, MAX_DECODED_BYTES, MAX_RAW_BYTES,
};
use crate::{Read, support};
use pulse_engine::{AgentUsageRecord, TokenTally};
use pulse_platform::Env;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const READER: crate::Reader = crate::Reader {
    clients: &["dsh"],
    inputs: None,
    read,
};

fn object<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|v| v.is_object())
}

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

fn transcript_files(env: &Env, roots: &[PathBuf]) -> Vec<PathBuf> {
    support::files(env.files.as_ref(), roots, &[], &[], &[])
        .into_iter()
        .filter(|file| {
            file.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| name.starts_with("session.") && name.contains(".jsonl"))
        })
        .collect()
}

fn decode_data(data: &[u8], raw_limit: usize, decoded_limit: usize) -> Result<Vec<u8>, Failure> {
    if !decoder::is_zstd(data) {
        return Ok(data.to_vec());
    }
    decoder::decode_with_limits(data, raw_limit, decoded_limit)
}

pub fn compressed_failure(data: &[u8], raw_limit: usize, decoded_limit: usize) -> Option<Failure> {
    if !decoder::is_zstd(data) {
        return None;
    }
    decode_data(data, raw_limit, decoded_limit).err()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn parse_file(env: &Env, file: &Path, notes: &mut Vec<&'static str>) -> Vec<AgentUsageRecord> {
    let Some(raw) = env.files.read(file) else {
        return vec![];
    };
    let data = match decode_data(&raw, MAX_RAW_BYTES, MAX_DECODED_BYTES) {
        Ok(data) => data,
        Err(_failure) => {
            if decoder::is_zstd(&raw) {
                notes.push("dsh compressed transcript could not be decoded");
            }
            return vec![];
        }
    };
    if data.is_empty() {
        return vec![];
    }

    let mut records = Vec::new();
    let mut session_id: Option<String> = None;
    let mut workspace: Option<String> = None;
    let mut seed_length: i64 = 0;
    let mut header_provider: Option<String> = None;
    let mut header_model: Option<String> = None;

    for line in lines(&data) {
        let Some(event) = parse_line(line) else {
            continue;
        };
        let Some(kind) = text(&event, "type") else {
            continue;
        };
        let seq = count(&event, "seq").unwrap_or(0);
        let payload = object(&event, "data");

        match kind {
            "session" => {
                if session_id.is_none() {
                    session_id = text(&event, "id").map(str::to_owned);
                }
                if workspace.is_none() {
                    workspace = text(&event, "cwd").map(str::to_owned);
                }
                if seed_length == 0 {
                    seed_length = count(&event, "seedLength").unwrap_or(0);
                }
            }
            "request/header" => {
                let config = payload
                    .and_then(|data| object(data, "header"))
                    .and_then(|header| object(header, "config"));
                if let Some(provider) = config.and_then(|c| text(c, "provider")) {
                    header_provider = Some(provider.to_owned());
                }
                if let Some(model) = config.and_then(|c| text(c, "model")) {
                    header_model = Some(model.to_owned());
                }
            }
            "assistant/message" | "compaction/summary" => {
                if seq < seed_length {
                    continue;
                }
                let Some(payload) = payload else {
                    continue;
                };
                let Some(usage) = object(payload, "usage") else {
                    continue;
                };
                let message = object(payload, "message");
                let source = message.and_then(|m| object(m, "source"));
                let response = source
                    .and_then(|s| object(s, "replayState"))
                    .and_then(|r| object(r, "response"));
                let model = response
                    .and_then(|r| text(r, "responseModel"))
                    .or_else(|| source.and_then(|s| text(s, "model")))
                    .or(header_model.as_deref());
                let provider = source
                    .and_then(|s| text(s, "provider"))
                    .or(header_provider.as_deref());
                let Some(model) = model else {
                    continue;
                };
                let Some(milliseconds) = count(&event, "time").filter(|ms| *ms > 0) else {
                    continue;
                };
                let Some(timestamp) = pulse_engine::swift_date::unix(milliseconds as f64 / 1000.0)
                else {
                    continue;
                };
                let reasoning = count(usage, "reasoningTokens").unwrap_or(0);
                let tally = TokenTally {
                    input: count(usage, "inputTokens").unwrap_or(0),
                    cache_write: count(usage, "cacheWriteTokens").unwrap_or(0),
                    cache_read: count(usage, "cacheReadTokens").unwrap_or(0),
                    // reasoningTokens is a subset of outputTokens.
                    output: support::output(
                        count(usage, "outputTokens").unwrap_or(0),
                        reasoning,
                        support::Reasoning::IncludedInOutput,
                    ),
                    ..Default::default()
                };
                let identity = if kind == "compaction/summary" {
                    text(payload, "compactionId")
                        .map(|id| format!("summary:cmp:{id}"))
                        .unwrap_or_else(|| format!("seq:{seq}"))
                } else if let Some(id) = message.and_then(|m| text(m, "id")) {
                    format!("msg:{id}")
                } else {
                    format!("assistant:seq:{seq}")
                };
                let key = format!(
                    "dsh:{identity}:{milliseconds}:{}:{model}:{}:{}:{}:{}:{reasoning}",
                    provider.unwrap_or(""),
                    tally.input,
                    tally.output,
                    tally.cache_read,
                    tally.cache_write
                );
                let fallback = file
                    .parent()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let resolved = session_id.as_deref().unwrap_or(&fallback).to_owned();
                let record = AgentUsageRecord {
                    timestamp,
                    model: model.to_owned(),
                    tally,
                    session_id: Some(resolved),
                    session_name: provider.map(str::to_owned),
                    title: None,
                    project: workspace.clone(),
                    deduplication_id: Some(key),
                    provider: None,
                    unclassified_tokens: 0,
                    is_aggregate: false,
                    is_partial: false,
                };
                if let Some(record) = support::structured(record) {
                    records.push(record);
                }
            }
            _ => {}
        }
    }
    records
}

pub fn records(env: &Env, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let mut notes = Vec::new();
    let mut records = Vec::new();
    for file in transcript_files(env, roots) {
        records.extend(parse_file(env, &file, &mut notes));
    }
    records
}

pub fn notes(env: &Env, roots: &[PathBuf]) -> Vec<String> {
    transcript_files(env, roots)
        .into_iter()
        .filter_map(|file| {
            let data = env.files.read(&file)?;
            compressed_failure(&data, MAX_RAW_BYTES, MAX_DECODED_BYTES)
                .map(|failure| format!("{}: {}", file_name(&file), failure.description()))
        })
        .collect()
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let mut notes = Vec::new();
    let mut records = Vec::new();
    for file in transcript_files(env, roots) {
        records.extend(parse_file(env, &file, &mut notes));
    }
    Read {
        records,
        notes,
        reads_own_log: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // StructuredLogReadersTests.dshNotesSurfaceSizeLimit
    #[test]
    fn compressed_failure_limits() {
        // Magic, a single raw block header carrying one byte "x".
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0x20, 1, 0x09, 0, 0];
        frame.extend_from_slice(b"x");
        assert_eq!(
            compressed_failure(&frame, 0, MAX_DECODED_BYTES),
            Some(Failure::TooLarge)
        );
        assert_eq!(compressed_failure(&frame, 1 << 20, MAX_DECODED_BYTES), None);
        assert_eq!(
            compressed_failure(b"not json\n", 0, MAX_DECODED_BYTES),
            None
        );
    }
}

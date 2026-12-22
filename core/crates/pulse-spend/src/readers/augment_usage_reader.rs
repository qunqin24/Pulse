//! Augment's per-session chat history, matching `AugmentUsageReader`.
use crate::{AgentUsageRecord, Reader, TokenTally, support::*};
use pulse_platform::Env;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub const READER: Reader = Reader {
    clients: &["augment"],
    inputs: None,
    read,
};

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> crate::Read {
    let fs = env.files.as_ref();
    let mut records = Vec::new();
    for file in files(fs, roots, &["json"], &[], &[]) {
        let Some(Value::Object(session)) = json(fs, &file) else {
            continue;
        };
        let session_id = session
            .get("sessionId")
            .and_then(text)
            .map(str::to_owned)
            .unwrap_or_else(|| stem(&file));
        let agent_model = session
            .get("agentState")
            .and_then(Value::as_object)
            .and_then(|state| state.get("modelId"))
            .and_then(text)
            .map(str::to_owned);
        let Some(turns) = object_array(session.get("chatHistory")) else {
            continue;
        };
        for (index, turn) in turns.into_iter().enumerate() {
            if turn.get("completed").and_then(Value::as_bool) != Some(true) {
                continue;
            }
            let Some(exchange) = turn.get("exchange").and_then(Value::as_object) else {
                continue;
            };
            let Some(usage) = last_usage(exchange) else {
                continue;
            };
            let Some(timestamp) = turn
                .get("finishedAt")
                .and_then(|value| event_time(value, false))
            else {
                continue;
            };
            let tally = tally_from_usage(usage);
            let model = exchange
                .get("model_id")
                .and_then(text)
                .map(str::to_owned)
                .or_else(|| agent_model.clone());
            let Some(model) = model else {
                continue;
            };
            let identity = exchange
                .get("request_id")
                .and_then(text)
                .map(str::to_owned)
                .or_else(|| turn.get("sequenceId").and_then(text).map(str::to_owned))
                .unwrap_or_else(|| index.to_string());
            let record = AgentUsageRecord {
                timestamp,
                model,
                tally,
                session_id: Some(session_id.clone()),
                session_name: Some(session_id.clone()),
                title: None,
                project: None,
                deduplication_id: Some(format!("augment:{session_id}:{identity}")),
                provider: None,
                unclassified_tokens: 0,
                is_aggregate: false,
                is_partial: false,
            };
            if let Some(record) = structured(record) {
                records.push(record);
            }
        }
    }
    crate::Read::from(records)
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned()
}

fn object_array(value: Option<&Value>) -> Option<Vec<&Map<String, Value>>> {
    let items = value?.as_array()?;
    items.iter().map(Value::as_object).collect()
}

fn tally_from_usage(usage: &Map<String, Value>) -> TokenTally {
    TokenTally {
        input: usage.get("input_tokens").and_then(count).unwrap_or(0),
        cache_write: usage
            .get("cache_creation_input_tokens")
            .and_then(count)
            .unwrap_or(0),
        cache_read: usage
            .get("cache_read_input_tokens")
            .and_then(count)
            .unwrap_or(0),
        output: usage.get("output_tokens").and_then(count).unwrap_or(0),
        ..Default::default()
    }
}

fn last_usage(exchange: &Map<String, Value>) -> Option<&Map<String, Value>> {
    let nodes = object_array(exchange.get("response_nodes"))?;
    for node in nodes.into_iter().rev() {
        let Some(usage) = node.get("token_usage").and_then(Value::as_object) else {
            continue;
        };
        if tally_from_usage(usage).total() > 0 {
            return Some(usage);
        }
    }
    None
}

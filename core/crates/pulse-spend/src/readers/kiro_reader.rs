//! Kiro's explicit-counter CLI session tree, matching `KiroReader`.
use crate::{AgentUsageRecord, Reader, TokenTally, support::*};
use pulse_engine::Instant;
use pulse_platform::{Env, Files};
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub const READER: Reader = Reader {
    clients: &["kiro"],
    inputs: Some(inputs),
    read,
};

fn inputs(env: &Env, _client: &str, _environment: &crate::Environment) -> Vec<PathBuf> {
    vec![env.paths.home().join(".kiro/sessions/cli")]
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> crate::Read {
    let fs = env.files.as_ref();
    let mut records = Vec::new();
    for path in files(fs, roots, &["json"], &[], &[]) {
        records.extend(read_header(fs, &path));
    }
    crate::Read::from(records)
}

fn read_header(fs: &dyn Files, header_file: &Path) -> Vec<AgentUsageRecord> {
    let Some(Value::Object(header)) = json(fs, header_file) else {
        return Vec::new();
    };
    let session = header
        .get("session_id")
        .and_then(text)
        .map(str::to_owned)
        .unwrap_or_else(|| stem(header_file));
    let model = model_id(&header)
        .map(str::to_owned)
        .unwrap_or_else(|| "auto".into());
    let project = header.get("cwd").and_then(text).map(str::to_owned);
    let prompts = prompt_timestamps(fs, header_file);
    let Some(state) = header.get("session_state").and_then(Value::as_object) else {
        return Vec::new();
    };
    let Some(conversation) = state
        .get("conversation_metadata")
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    let Some(turns) = object_array(conversation.get("user_turn_metadatas")) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    for (index, turn) in turns.into_iter().enumerate() {
        let input = turn
            .get("input_token_count")
            .map(clamped_count)
            .unwrap_or(0);
        let output = turn
            .get("output_token_count")
            .map(clamped_count)
            .unwrap_or(0);
        if input <= 0 && output <= 0 {
            continue;
        }
        let message_ids = string_array(turn.get("message_ids"));
        let prompt = message_ids
            .into_iter()
            .filter_map(|id| prompts.get(id))
            .min()
            .copied();
        let end = turn.get("end_timestamp").and_then(number).and_then(epoch);
        let Some(timestamp) = prompt.or(end) else {
            continue;
        };
        records.push(AgentUsageRecord {
            timestamp,
            model: model.clone(),
            tally: TokenTally {
                input,
                output,
                ..Default::default()
            },
            session_id: Some(session.clone()),
            session_name: None,
            title: None,
            project: project.clone(),
            deduplication_id: Some(format!("{session}:{index}")),
            provider: None,
            unclassified_tokens: 0,
            is_aggregate: false,
            is_partial: false,
        });
    }
    records
}

fn model_id(header: &Map<String, Value>) -> Option<&str> {
    header
        .get("session_state")?
        .as_object()?
        .get("rts_model_state")?
        .as_object()?
        .get("model_info")?
        .as_object()?
        .get("model_id")
        .and_then(text)
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned()
}

fn prompt_timestamps(fs: &dyn Files, header_file: &Path) -> BTreeMap<String, Instant> {
    let mut times = BTreeMap::new();
    let sidecar = header_file.with_extension("jsonl");
    let Some(data) = fs.read(&sidecar) else {
        return times;
    };
    for line in json_lines(&data) {
        if line.get("kind").and_then(Value::as_str) != Some("Prompt") {
            continue;
        }
        let Some(data) = line.get("data").and_then(Value::as_object) else {
            continue;
        };
        let Some(message) = data.get("message_id").and_then(text) else {
            continue;
        };
        let Some(meta) = data.get("meta").and_then(Value::as_object) else {
            continue;
        };
        let Some(seconds) = meta.get("timestamp").and_then(number) else {
            continue;
        };
        let Some(timestamp) = epoch(seconds) else {
            continue;
        };
        times.insert(message.to_owned(), timestamp);
    }
    times
}

fn object_array(value: Option<&Value>) -> Option<Vec<&Map<String, Value>>> {
    let items = value?.as_array()?;
    items.iter().map(Value::as_object).collect()
}

fn string_array(value: Option<&Value>) -> Vec<&str> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::offline;
    use std::collections::BTreeMap;

    // DatabaseLogReadersTests.kiroOnlyRealCounters
    #[test]
    fn inputs_default() {
        let env = offline(PathBuf::from("/home/user"), Instant::UNIX_EPOCH);
        assert_eq!(
            inputs(&env, "kiro", &BTreeMap::new()),
            vec![PathBuf::from("/home/user/.kiro/sessions/cli")]
        );
    }
}

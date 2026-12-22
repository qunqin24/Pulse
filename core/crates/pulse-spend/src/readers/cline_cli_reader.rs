//! The Cline CLI's session store, matching `ClineCLIReader`.
use crate::{AgentUsageRecord, Reader, TokenTally, support::*};
use pulse_platform::Env;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub const READER: Reader = Reader {
    clients: &["cline"],
    inputs: Some(inputs),
    read,
};

fn inputs(env: &Env, _client: &str, environment: &crate::Environment) -> Vec<PathBuf> {
    let value = |key: &str| environment.get(key).map(String::as_str).and_then(non_blank);
    if let Some(path) = value("CLINE_SESSION_DATA_DIR") {
        return vec![PathBuf::from(path)];
    }
    if let Some(path) = value("CLINE_DATA_DIR") {
        return vec![PathBuf::from(path).join("sessions")];
    }
    if let Some(path) = value("CLINE_DIR") {
        return vec![PathBuf::from(path).join("data").join("sessions")];
    }
    vec![env.paths.home().join(".cline/data/sessions")]
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> crate::Read {
    let fs = env.files.as_ref();
    let mut found: Vec<PathBuf> = files(fs, roots, &["json"], &[], &[])
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".messages.json"))
        })
        .collect();
    found.sort_by(|left, right| left.to_string_lossy().cmp(&right.to_string_lossy()));
    let mut records = Vec::new();
    for file in found {
        records.extend(parse_file(fs, &file));
    }
    crate::Read::from(records)
}

fn parse_file(fs: &dyn pulse_platform::Files, file: &Path) -> Vec<AgentUsageRecord> {
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let stem = name.strip_suffix(".messages.json").unwrap_or(name);
    let Some(Value::Object(root)) = json(fs, file) else {
        return Vec::new();
    };
    let manifest_value = file
        .parent()
        .map(|directory| directory.join(format!("{stem}.json")))
        .and_then(|path| json(fs, &path));
    let manifest = manifest_value.as_ref().and_then(Value::as_object);
    let messages: Vec<&Map<String, Value>> = match root.get("messages").and_then(Value::as_array) {
        Some(items) if items.iter().all(Value::is_object) => {
            items.iter().filter_map(Value::as_object).collect()
        }
        _ => Vec::new(),
    };
    let session = root
        .get("sessionId")
        .and_then(text)
        .map(str::to_owned)
        .or_else(|| {
            manifest
                .and_then(|m| m.get("sessionId"))
                .and_then(text)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| stem.to_owned());
    let project = manifest
        .and_then(|m| {
            m.get("workspace_root")
                .and_then(text)
                .or_else(|| m.get("cwd").and_then(text))
        })
        .map(str::to_owned);
    let title = manifest
        .and_then(|m| m.get("metadata"))
        .and_then(Value::as_object)
        .and_then(|meta| meta.get("title"))
        .and_then(text)
        .map(str::to_owned);
    let manifest_model = manifest
        .and_then(|m| m.get("model"))
        .and_then(text)
        .map(str::to_owned);
    let mut records = Vec::new();
    for (index, message) in messages.into_iter().enumerate() {
        if message.get("role").and_then(text) != Some("assistant") {
            continue;
        }
        let Some(metrics) = message.get("metrics").and_then(Value::as_object) else {
            continue;
        };
        let Some(timestamp) = message.get("ts").and_then(|value| timestamp(value, true)) else {
            continue;
        };
        let cache_read = metrics.get("cacheReadTokens").and_then(count).unwrap_or(0);
        let cache_write = metrics.get("cacheWriteTokens").and_then(count).unwrap_or(0);
        let input = metrics
            .get("inputTokens")
            .and_then(count)
            .unwrap_or(0)
            .saturating_sub(cache_read)
            .saturating_sub(cache_write)
            .max(0);
        let tally = TokenTally {
            input,
            cache_write,
            cache_read,
            output: metrics.get("outputTokens").and_then(count).unwrap_or(0),
            ..Default::default()
        };
        if tally.total() <= 0 {
            continue;
        }
        let model = message
            .get("modelInfo")
            .and_then(Value::as_object)
            .and_then(|info| info.get("id"))
            .and_then(text)
            .or(manifest_model.as_deref());
        let Some(model) = model else {
            continue;
        };
        let message_id = message
            .get("id")
            .and_then(text)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("line{index}"));
        records.push(AgentUsageRecord {
            timestamp,
            model: model.to_owned(),
            tally,
            session_id: Some(session.clone()),
            session_name: None,
            title: title.clone(),
            project: project.clone(),
            deduplication_id: Some(format!("cline:{session}:{message_id}")),
            provider: None,
            unclassified_tokens: 0,
            is_aggregate: false,
            is_partial: false,
        });
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_engine::Instant;
    use pulse_platform::replay::offline;
    use std::collections::BTreeMap;

    // EditorLogReadersCatalogTests.clineCLIInputs
    #[test]
    fn inputs_honor_environment_overrides() {
        let env = offline(PathBuf::from("/Users/test"), Instant::UNIX_EPOCH);
        let paths = |pair: Option<(&str, &str)>| {
            let mut variables = BTreeMap::new();
            if let Some((key, value)) = pair {
                variables.insert(key.to_owned(), value.to_owned());
            }
            inputs(&env, "cline", &variables)
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert!(paths(None).contains(&"/Users/test/.cline/data/sessions".into()));
        assert!(
            paths(Some(("CLINE_SESSION_DATA_DIR", "/data/cline-sessions")))
                .contains(&"/data/cline-sessions".into())
        );
        assert!(
            paths(Some(("CLINE_DATA_DIR", "/data/cline"))).contains(&"/data/cline/sessions".into())
        );
        assert!(
            paths(Some(("CLINE_DIR", "/data/cline-dir")))
                .contains(&"/data/cline-dir/data/sessions".into())
        );
        assert!(
            paths(Some(("CLINE_SESSION_DATA_DIR", "   ")))
                .contains(&"/Users/test/.cline/data/sessions".into())
        );
    }
}

//! Hindsight's mirrored `llm-requests` ledger, one record per JSONL line.
use crate::{
    AgentUsageRecord, Read, Reader, Records, TokenTally,
    support::{count, files, json_lines, text, timestamp},
};
use pulse_platform::Env;
use std::path::PathBuf;

fn title(operation: Option<&str>, scope: Option<&str>) -> Option<String> {
    match (operation, scope) {
        (Some(operation), Some(scope)) if operation == scope => Some(operation.to_owned()),
        (Some(operation), Some(scope)) => Some(format!("{operation} / {scope}")),
        (Some(operation), None) => Some(operation.to_owned()),
        (None, Some(scope)) => Some(scope.to_owned()),
        (None, None) => None,
    }
}

fn records_at(fs: &dyn pulse_platform::Files, path: &std::path::Path) -> Vec<AgentUsageRecord> {
    let Some(data) = fs.read(path) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    for line in json_lines(&data) {
        let Some(id) = line.get("id").and_then(text) else {
            continue;
        };
        let Some(model) = line.get("model").and_then(text) else {
            continue;
        };
        let Some(at) = line.get("started_at").and_then(|v| timestamp(v, false)) else {
            continue;
        };
        if line
            .get("total_tokens")
            .and_then(count)
            .is_some_and(|total| total <= 0)
        {
            continue;
        }
        let input = line.get("input_tokens").and_then(count).unwrap_or(0);
        let output = line.get("output_tokens").and_then(count).unwrap_or(0);
        if input <= 0 && output <= 0 {
            continue;
        }
        let cached = line.get("cached_tokens").and_then(count).unwrap_or(0);
        let tally = TokenTally {
            input,
            cache_write: 0,
            cache_read: cached,
            output,
            ..Default::default()
        };
        records.push(AgentUsageRecord {
            timestamp: at,
            model: model.to_owned(),
            tally,
            session_id: Some(line.get("trace_id").and_then(text).unwrap_or(id).to_owned()),
            title: title(
                line.get("operation").and_then(text),
                line.get("scope").and_then(text),
            ),
            project: line.get("bank").and_then(text).map(str::to_owned),
            deduplication_id: Some(format!("hindsight:{id}")),
            ..Default::default()
        });
    }
    records
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let mut records = Vec::new();
    for path in files(env.files.as_ref(), roots, &["jsonl"], &[], &[]) {
        records.extend(records_at(env.files.as_ref(), &path));
    }
    records.into()
}

pub const READER: Reader = Reader {
    clients: &["hindsight"],
    inputs: None,
    read: read as Records,
};

#[cfg(test)]
mod tests {
    use super::*;

    // CapturedUsageReadersTests.hindsight
    #[test]
    fn title_combines_operation_and_scope() {
        assert_eq!(
            title(Some("chat"), Some("bank-a")).as_deref(),
            Some("chat / bank-a")
        );
        assert_eq!(title(Some("chat"), Some("chat")).as_deref(), Some("chat"));
        assert_eq!(title(Some("chat"), None).as_deref(), Some("chat"));
        assert_eq!(title(None, Some("bank-a")).as_deref(), Some("bank-a"));
        assert_eq!(title(None, None), None);
    }
}

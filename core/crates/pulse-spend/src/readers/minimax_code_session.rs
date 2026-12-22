use crate::{AgentUsageRecord, Read, support};
use pulse_platform::Env;
use serde_json::Value;
use std::path::PathBuf;

pub const READER: crate::Reader = crate::Reader {
    clients: &["mcode-native"],
    inputs: None,
    read: records,
};

fn records(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let mut files = support::files(env.files.as_ref(), roots, &["jsonl"], &[], &[]);
    files.retain(|file| file.file_name().and_then(|s| s.to_str()) == Some("messages.jsonl"));

    let mut records = Vec::new();
    for file in files {
        let Some(session) = file
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|s| s.to_str())
        else {
            continue;
        };
        let Some(data) = env.files.read(&file) else {
            continue;
        };
        for row in support::json_lines(&data) {
            if let Some(record) = record(&row, session) {
                records.push(record);
            }
        }
    }
    records.into()
}

fn record(row: &Value, session: &str) -> Option<AgentUsageRecord> {
    let message = row.get("message").filter(|v| v.is_object())?;
    if message.get("role").and_then(support::text) != Some("assistant") {
        return None;
    }
    let usage = message.get("usage").filter(|v| v.is_object())?;
    let parts = crate::pi::usage(usage);
    if parts.tally.total() <= 0 && parts.unclassified <= 0 {
        return None;
    }
    let model = message
        .get("model")
        .and_then(support::text)
        .map(str::to_owned)?;
    let timestamp = message
        .get("timestamp")
        .and_then(|v| support::timestamp(v, true))
        .or_else(|| {
            row.get("timestamp")
                .and_then(|v| support::timestamp(v, true))
        })?;
    let deduplication_id = row
        .get("message_id")
        .and_then(support::text)
        .map(|id| format!("mcode:message:{id}"));
    Some(AgentUsageRecord {
        timestamp,
        model,
        tally: parts.tally,
        session_id: Some(session.to_owned()),
        session_name: None,
        title: None,
        project: None,
        deduplication_id,
        provider: None,
        unclassified_tokens: parts.unclassified,
        is_aggregate: false,
        is_partial: false,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    // CapturedUsageReadersTests.catalog
    #[test]
    fn mcode_roots() {
        let env = pulse_platform::replay::offline(
            "/home/tester".into(),
            pulse_engine::Instant::UNIX_EPOCH,
        );
        let mut vars = BTreeMap::new();
        vars.insert("TOKSCALE_CONFIG_DIR".to_owned(), "/opt/tokscale".to_owned());
        assert_eq!(
            crate::inputs(&env, "mcode", &vars),
            [
                PathBuf::from("/home/tester/.minimax/v2/sessions"),
                PathBuf::from("/opt/tokscale/headless/mcode"),
                PathBuf::from("/home/tester/Library/Application Support/Pulse/UsageImports/mcode"),
            ]
        );
    }
}

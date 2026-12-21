use crate::{AgentUsageRecord, Environment, Read, Reader, TokenTally, support::*};
use pulse_platform::{Env, Files};
use serde_json::Value;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

pub const READER: Reader = Reader {
    clients: &["opencodereview"],
    inputs: Some(inputs),
    read: read,
};

fn inputs(env: &Env, _client: &str, _vars: &Environment) -> Vec<PathBuf> {
    vec![env.paths.home().join(".opencodereview/sessions")]
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let mut files = files(env.files.as_ref(), roots, &["jsonl"], &[], &[]);
    files.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    let mut seen: HashSet<String> = HashSet::new();
    let mut records: Vec<AgentUsageRecord> = Vec::new();
    let mut skipped_unprovable = false;

    for file in &files {
        let (parsed, skipped) = parse(env.files.as_ref(), file);
        skipped_unprovable |= skipped;
        for record in parsed {
            if let Some(id) = &record.deduplication_id {
                if !seen.insert(id.clone()) {
                    continue;
                }
            }
            records.push(record);
        }
    }

    if skipped_unprovable {
        for record in &mut records {
            record.is_partial = true;
        }
    }
    Read::from(records)
}

fn field(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(text).map(str::to_owned)
}

fn parse(fs: &dyn Files, file: &Path) -> (Vec<AgentUsageRecord>, bool) {
    let Some(data) = fs.read(file) else {
        return (Vec::new(), false);
    };
    let fragment = digest(&data);
    let rows: Vec<Value> = json_lines(&data).collect();
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned();

    let mut session_from_start: Option<String> = None;
    let mut cwd: Option<String> = None;
    let mut start_model: Option<String> = None;
    for row in &rows {
        if field(row, "type").as_deref() != Some("session_start") {
            continue;
        }
        if let Some(session) = field(row, "sessionId") {
            session_from_start = Some(session);
        }
        if let Some(path) = field(row, "cwd") {
            cwd = Some(path);
        }
        if let Some(model) = field(row, "model").and_then(|raw| model_id(&raw).map(str::to_owned)) {
            start_model = Some(model);
        }
    }

    let mut records = Vec::new();
    let mut skipped_unprovable = false;
    for (index, row) in rows.iter().enumerate() {
        if field(row, "type").as_deref() != Some("llm_response") {
            continue;
        }
        let (Some(end), Some(usage)) = (
            row.get("timestamp").and_then(|v| timestamp(v, true)),
            row.get("usage").filter(|v| v.is_object()),
        ) else {
            continue;
        };

        let (parts, unprovable) = parts(usage);
        if unprovable {
            skipped_unprovable = true;
            continue;
        }
        if parts.tally.total() + parts.unclassified <= 0 {
            continue;
        }

        let duration = row.get("duration_ms").and_then(count).unwrap_or(0);
        let start = if duration > 0 {
            chrono::TimeDelta::try_milliseconds(duration)
                .and_then(|delta| end.checked_sub_signed(delta))
                .unwrap_or(end)
        } else {
            end
        };

        let session = field(row, "sessionId")
            .or_else(|| session_from_start.clone())
            .unwrap_or_else(|| stem.clone());
        let model = field(row, "model")
            .and_then(|raw| model_id(&raw).map(str::to_owned))
            .or_else(|| start_model.clone());
        let Some(model) = model else {
            continue;
        };

        let identity = match field(row, "uuid") {
            Some(uuid) => format!("opencodereview:{session}:uuid:{uuid}"),
            None => {
                format!("opencodereview:{session}:fragment:{fragment}:line:{index}")
            }
        };

        records.push(AgentUsageRecord {
            timestamp: start,
            model,
            tally: parts.tally,
            session_id: Some(session),
            project: cwd.clone(),
            deduplication_id: Some(identity),
            unclassified_tokens: parts.unclassified,
            ..Default::default()
        });
    }
    (records, skipped_unprovable)
}

fn parts(usage: &Value) -> (UsageParts, bool) {
    let prompt = first_count(usage, &["prompt_tokens", "promptTokens"]);
    let completion = first_count(usage, &["completion_tokens", "completionTokens"]);
    let cache_read = first_count(usage, &["cache_read_tokens", "cacheReadTokens"]);
    let cache_write = first_count(usage, &["cache_write_tokens", "cacheWriteTokens"]);
    let total = first_count(usage, &["total_tokens", "totalTokens", "total"]);

    let names_a_kind =
        prompt.is_some() || completion.is_some() || cache_read.is_some() || cache_write.is_some();
    if !names_a_kind {
        if let Some(total) = total.filter(|total| *total > 0) {
            return (
                UsageParts {
                    tally: TokenTally::default(),
                    unclassified: total,
                },
                false,
            );
        }
    }

    let prompt_value = prompt.unwrap_or(0);
    let completion_value = completion.unwrap_or(0);
    let cache_read_value = cache_read.unwrap_or(0);
    let cache_write_value = cache_write.unwrap_or(0);
    let disjoint = prompt_value + completion_value + cache_read_value + cache_write_value;

    if let Some(total) = total.filter(|total| *total > 0) {
        if total == disjoint {
            return (
                UsageParts {
                    tally: TokenTally {
                        input: prompt_value,
                        cache_write: cache_write_value,
                        cache_read: cache_read_value,
                        output: completion_value,
                        ..Default::default()
                    },
                    unclassified: 0,
                },
                false,
            );
        }
        if total == prompt_value + completion_value && total != disjoint {
            return (
                UsageParts {
                    tally: TokenTally {
                        input: (prompt_value - cache_read_value - cache_write_value).max(0),
                        cache_write: cache_write_value,
                        cache_read: cache_read_value,
                        output: completion_value,
                        ..Default::default()
                    },
                    unclassified: 0,
                },
                false,
            );
        }
        return (
            UsageParts {
                tally: TokenTally::default(),
                unclassified: total,
            },
            false,
        );
    }

    if cache_read_value != 0 || cache_write_value != 0 {
        return (
            UsageParts {
                tally: TokenTally::default(),
                unclassified: 0,
            },
            true,
        );
    }
    (
        UsageParts {
            tally: TokenTally {
                input: prompt_value,
                output: completion_value,
                ..Default::default()
            },
            unclassified: 0,
        },
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::offline;
    use pulse_engine::Instant;

    #[test]
    fn inputs_name_sessions() {
        let env = offline("/Users/nobody".into(), Instant::UNIX_EPOCH);
        let roots = inputs(&env, "opencodereview", &Environment::new());
        assert_eq!(
            roots,
            [PathBuf::from("/Users/nobody/.opencodereview/sessions")]
        );
    }
}

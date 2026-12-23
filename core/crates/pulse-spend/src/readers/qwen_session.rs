use crate::{AgentUsageRecord, Read, support};
use pulse_platform::Env;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const READER: crate::Reader = crate::Reader {
    clients: &["qwen"],
    inputs: None,
    read: records,
};

fn records(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let mut records = Vec::new();
    let mut incomplete = false;

    for file in support::files(env.files.as_ref(), roots, &["jsonl"], &[], &[]) {
        let Some(data) = env.files.read(&file) else {
            continue;
        };
        let fragment = support::digest(&data);
        let project = project_segment(&file);
        let file_stem = file_stem(&file);
        let fallback_id = match &project {
            Some(project) => format!("{project}-{file_stem}"),
            None => file_stem,
        };
        let mut emitted = 0usize;

        for row in support::json_lines(&data) {
            if row.get("type").and_then(Value::as_str) != Some("assistant") {
                continue;
            }
            let Some(metadata) = row.get("usageMetadata").filter(|v| v.is_object()) else {
                continue;
            };
            let Some((tally, unclassified)) = decode(metadata) else {
                continue;
            };
            if tally.total() <= 0 && unclassified <= 0 {
                continue;
            }
            let parsed = row
                .get("model")
                .and_then(support::text)
                .map(str::to_owned)
                .zip(
                    row.get("timestamp")
                        .and_then(|v| support::timestamp(v, false)),
                );
            let Some((model, timestamp)) = parsed else {
                incomplete = true;
                continue;
            };

            let session_id = row
                .get("sessionId")
                .and_then(support::text)
                .map(str::to_owned)
                .unwrap_or_else(|| fallback_id.clone());
            let message_id = row
                .get("id")
                .and_then(support::text)
                .or_else(|| row.get("messageId").and_then(support::text))
                .map(str::to_owned);
            let identity = match message_id {
                Some(id) => format!("{session_id}:{id}"),
                None => format!("{session_id}:{fragment}:{emitted}"),
            };
            records.push(AgentUsageRecord {
                timestamp,
                model,
                tally,
                session_id: Some(session_id),
                session_name: None,
                title: None,
                project: project.clone(),
                deduplication_id: Some(format!("qwen:{identity}")),
                provider: None,
                unclassified_tokens: unclassified,
                is_aggregate: false,
                is_partial: false,
            });
            emitted += 1;
        }
    }

    if incomplete {
        for record in &mut records {
            record.is_partial = true;
        }
    }
    records.into()
}

fn file_stem(file: &Path) -> String {
    file.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned()
}

fn project_segment(file: &Path) -> Option<String> {
    let raw = pulse_platform::path_text(file);
    let parts: Vec<&str> = raw.split('/').collect();
    let index = parts.iter().rposition(|part| *part == "projects")?;
    let segment = *parts.get(index + 1)?;
    (!segment.is_empty()).then(|| segment.to_owned())
}

/// Decodes one Gemini-shaped `usageMetadata` object.
fn decode(metadata: &Value) -> Option<(crate::TokenTally, i64)> {
    let count = |key: &str| metadata.get(key).and_then(support::count);
    let prompt = count("promptTokenCount");
    let candidates = count("candidatesTokenCount");
    let thoughts = count("thoughtsTokenCount");
    let cached = count("cachedContentTokenCount");
    let total = count("totalTokenCount")
        .or_else(|| count("total"))
        .or_else(|| count("total_tokens"));

    if prompt.is_none()
        && candidates.is_none()
        && thoughts.is_none()
        && cached.is_none()
        && total.is_none()
    {
        return None;
    }

    let prompt_count = prompt.unwrap_or(0);
    let cached_count = cached.unwrap_or(0);
    let output = candidates
        .unwrap_or(0)
        .saturating_add(thoughts.unwrap_or(0));

    if let Some(total) = total {
        let included = prompt_count.saturating_add(output);
        let disjoint = prompt_count
            .saturating_add(cached_count)
            .saturating_add(output);
        if cached_count == 0 {
            if total != included {
                return Some((crate::TokenTally::default(), total));
            }
            return Some((
                crate::TokenTally {
                    input: prompt_count,
                    output,
                    ..Default::default()
                },
                0,
            ));
        }
        if total == included && total != disjoint {
            return Some((
                crate::TokenTally {
                    input: prompt_count.saturating_sub(cached_count).max(0),
                    cache_read: cached_count,
                    output,
                    ..Default::default()
                },
                0,
            ));
        }
        if total == disjoint && total != included {
            return Some((
                crate::TokenTally {
                    input: prompt_count,
                    cache_read: cached_count,
                    output,
                    ..Default::default()
                },
                0,
            ));
        }
        return Some((crate::TokenTally::default(), total));
    }

    Some((
        crate::TokenTally {
            input: prompt_count.saturating_sub(cached_count).max(0),
            cache_read: cached_count,
            output,
            ..Default::default()
        },
        0,
    ))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    // SessionLogReadersTests.inputsNameDocumentedRoots
    #[test]
    fn inputs_path() {
        let env = pulse_platform::replay::offline(
            "/Users/test".into(),
            pulse_engine::Instant::UNIX_EPOCH,
        );
        assert_eq!(
            crate::inputs(&env, "qwen", &Default::default()),
            [PathBuf::from("/Users/test/.qwen/projects")]
        );
    }
}

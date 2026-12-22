use crate::support::{count, files, json, text, timestamp};
use crate::{AgentUsageRecord, Read, TokenTally};
use pulse_platform::{Env, Files};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const READER: crate::Reader = crate::Reader {
    clients: &["droid"],
    inputs: None,
    read,
};

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let fs = env.files.as_ref();
    let paths: Vec<PathBuf> = files(fs, roots, &["json"], &[], &[])
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".settings.json"))
        })
        .collect();

    let mut records = Vec::new();
    let mut incomplete = false;
    for path in paths {
        let evaluation = evaluate(fs, &path);
        if let Some(record) = evaluation.record {
            records.push(record);
        }
        if evaluation.saw_unusable_usage {
            incomplete = true;
        }
    }
    if incomplete {
        for record in &mut records {
            record.is_partial = true;
        }
    }
    Read::from(records)
}

struct Evaluation {
    record: Option<AgentUsageRecord>,
    saw_unusable_usage: bool,
}

struct Decoded {
    tally: TokenTally,
    unclassified: i64,
    is_partial: bool,
}

fn evaluate(fs: &dyn Files, path: &Path) -> Evaluation {
    let empty = Evaluation {
        record: None,
        saw_unusable_usage: false,
    };
    let Some(Value::Object(root)) = json(fs, path) else {
        return empty;
    };
    let Some(Value::Object(usage)) = root.get("tokenUsage") else {
        return empty;
    };
    let Some(counts) = decode(usage) else {
        return empty;
    };
    if counts.tally.total() <= 0 && counts.unclassified <= 0 {
        return empty;
    }
    let Some(timestamp) = root
        .get("providerLockTimestamp")
        .and_then(|value| timestamp(value, false))
    else {
        return Evaluation {
            record: None,
            saw_unusable_usage: true,
        };
    };
    let session = session_id(path);
    let deduplication_id = format!("droid:{session}");
    let model = normalize(root.get("model"))
        .or_else(|| transcript_model(fs, path))
        .or_else(|| provider_default(root.get("providerLock")));
    let Some(model) = model else {
        return Evaluation {
            record: None,
            saw_unusable_usage: true,
        };
    };
    Evaluation {
        record: Some(AgentUsageRecord {
            timestamp,
            model,
            tally: counts.tally,
            session_id: Some(session),
            deduplication_id: Some(deduplication_id),
            unclassified_tokens: counts.unclassified,
            is_aggregate: true,
            is_partial: counts.is_partial,
            ..Default::default()
        }),
        saw_unusable_usage: false,
    }
}

fn session_id(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if let Some(stem) = name.strip_suffix(".settings.json") {
        return stem.to_owned();
    }
    Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_owned()
}

fn normalize(raw: Option<&Value>) -> Option<String> {
    let raw = raw.and_then(text)?.to_owned();
    let value = raw.strip_prefix("custom:").unwrap_or(&raw);
    let mut stripped = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '[' {
            let mut inside = String::new();
            let mut closed = false;
            for next in chars.by_ref() {
                if next == ']' {
                    closed = true;
                    break;
                }
                inside.push(next);
            }
            if !closed {
                stripped.push('[');
                stripped.push_str(&inside);
            }
        } else {
            stripped.push(c);
        }
    }
    let trimmed = stripped.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn transcript_model(fs: &dyn Files, path: &Path) -> Option<String> {
    let directory = path.parent()?;
    let transcript = directory.join(format!("{}.jsonl", session_id(path)));
    let data = fs.read(&transcript)?;
    for line in data.split(|&byte| byte == b'\n') {
        let Ok(text_line) = std::str::from_utf8(line) else {
            continue;
        };
        let Some(index) = text_line.find("Model:") else {
            continue;
        };
        let remainder = text_line[index + "Model:".len()..].trim_start_matches([' ', '\t']);
        let name: String = remainder
            .chars()
            .take_while(|c| !c.is_whitespace() && !['<', '"', '\\'].contains(c))
            .collect();
        if let Some(normalized) = normalize(Some(&Value::String(name))) {
            return Some(normalized);
        }
    }
    None
}

fn provider_default(provider: Option<&Value>) -> Option<String> {
    let provider = provider.and_then(text)?.to_lowercase();
    if provider.is_empty() {
        return None;
    }
    if provider.contains("anthropic") || provider.contains("claude") {
        return Some("claude-unknown".into());
    }
    if provider.contains("openai") || provider.contains("gpt") {
        return Some("gpt-unknown".into());
    }
    if provider.contains("google") || provider.contains("gemini") {
        return Some("gemini-unknown".into());
    }
    if provider.contains("xai") || provider.contains("grok") {
        return Some("grok-unknown".into());
    }
    Some(format!("{provider}-unknown"))
}

fn decode(usage: &serde_json::Map<String, Value>) -> Option<Decoded> {
    let field = |key: &str| usage.get(key).and_then(count);
    let input = field("inputTokens");
    let output = field("outputTokens");
    let thinking = field("thinkingTokens");
    let cache_write = field("cacheCreationTokens");
    let cache_read = field("cacheReadTokens");
    let total = field("totalTokens")
        .or_else(|| field("total"))
        .or_else(|| field("total_tokens"));

    let any = input.is_some()
        || output.is_some()
        || thinking.is_some()
        || cache_write.is_some()
        || cache_read.is_some()
        || total.is_some();
    if !any {
        return None;
    }

    let i = input.unwrap_or_default();
    let o = output.unwrap_or_default();
    let k = thinking.unwrap_or_default();
    let cw = cache_write.unwrap_or_default();
    let cr = cache_read.unwrap_or_default();
    let output_bucket = output.or(thinking).unwrap_or_default();

    if let Some(total) = total {
        let reduced = (i - cr - cw).max(0);
        let variants = [
            (i, cw, cr, o.saturating_add(k)),
            (reduced, cw, cr, o.saturating_add(k)),
            (i, cw, cr, o),
            (reduced, cw, cr, o),
        ];
        for (input, cache_write, cache_read, output) in variants {
            if input as i128 + cache_write as i128 + cache_read as i128 + output as i128
                == total as i128
            {
                return Some(Decoded {
                    tally: TokenTally {
                        input,
                        cache_write,
                        cache_read,
                        output,
                        ..Default::default()
                    },
                    unclassified: 0,
                    is_partial: false,
                });
            }
        }
        return Some(Decoded {
            tally: TokenTally::default(),
            unclassified: total,
            is_partial: false,
        });
    }

    if cr == 0 && cw == 0 {
        return Some(Decoded {
            tally: TokenTally {
                input: i,
                cache_write: 0,
                cache_read: 0,
                output: output_bucket,
                ..Default::default()
            },
            unclassified: 0,
            is_partial: k > 0,
        });
    }

    Some(Decoded {
        tally: TokenTally {
            output: output_bucket,
            ..Default::default()
        },
        unclassified: i,
        is_partial: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Environment;
    use pulse_engine::Instant;
    use pulse_platform::replay::offline;

    // SessionLogReadersTests.inputsNameDocumentedRoots,
    // SpendAgentCatalogTests.missingRootYieldsNothing
    #[test]
    fn documented_root_and_missing_root() {
        let env = offline("/Users/test".into(), Instant::UNIX_EPOCH);
        assert_eq!(
            crate::inputs(&env, "droid", &Environment::new()).first(),
            Some(&PathBuf::from("/Users/test/.factory/sessions"))
        );
        let missing = PathBuf::from("/tmp/pulse-catalog-missing");
        let read = (READER.read)(&env, "droid", &[missing]);
        assert!(read.records.is_empty() && read.notes.is_empty());
    }
}

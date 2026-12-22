use crate::{Read, Reader, support};
use chrono::TimeZone;
use pulse_engine::{AgentUsageRecord, Instant, TokenTally};
use pulse_platform::Env;
use regex::Regex;
use serde_json::Value;
use std::path::PathBuf;

pub const READER: Reader = Reader {
    clients: &["lmstudio"],
    inputs: None,
    read,
};

const PROMPT_KEYS: &[&str] = &[
    "prompt_tokens",
    "promptTokens",
    "input_tokens",
    "inputTokens",
];
const COMPLETION_KEYS: &[&str] = &[
    "completion_tokens",
    "completionTokens",
    "output_tokens",
    "outputTokens",
];
const TOTAL_KEYS: &[&str] = &["total_tokens", "totalTokens"];
const PROMPT_DETAIL_KEYS: &[&str] = &[
    "prompt_tokens_details",
    "input_tokens_details",
    "inputTokensDetails",
];
const OUTPUT_DETAIL_KEYS: &[&str] = &[
    "output_tokens_details",
    "completion_tokens_details",
    "outputTokensDetails",
];
const ID_PATTERN: &str = r#""id"\s*:\s*"([^"]*)""#;
const MODEL_PATTERN: &str = r#""model"\s*:\s*"([^"]*)""#;
const TIME_PATTERN: &str = r"(\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}:\d{2})";

struct Resolved {
    tally: TokenTally,
    unclassified: i64,
    any: bool,
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let mut records = Vec::new();
    for file in support::files(env.files.as_ref(), roots, &["log"], &[], &[]) {
        let Some(bytes) = env.files.read(&file) else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let path_text = env.files.canonical(&file).to_string_lossy().into_owned();
        let session_name = file
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());

        let mut cursor = 0usize;
        while let Some(rest) = text.get(cursor..) {
            let Some(offset) = rest.find("\"usage\"") else {
                break;
            };
            let marker_start = cursor.saturating_add(offset);
            let marker_end = marker_start.saturating_add("\"usage\"".len());
            let Some((block, end)) = usage_block(&text, marker_end) else {
                cursor = marker_end;
                continue;
            };
            cursor = end;

            let Ok(value) = serde_json::from_str::<Value>(block) else {
                continue;
            };
            if !value.is_object() {
                continue;
            }

            let context_start = preceding_start(&text, marker_start);
            let context = text.get(context_start..marker_start).unwrap_or("");
            let Some(timestamp) = log_timestamp(context) else {
                continue;
            };
            let Some(model) = last_capture(MODEL_PATTERN, context) else {
                continue;
            };
            let resolved = counts(&value);
            if !resolved.any {
                continue;
            }

            let character_offset = text
                .get(..marker_start)
                .map_or(0, |prefix| prefix.chars().count());
            let identity = last_capture(ID_PATTERN, context).unwrap_or_else(|| {
                let seed = format!(
                    "{}:{}:{}:{}:{}:{}:{}",
                    path_text,
                    character_offset,
                    model,
                    resolved.tally.input,
                    resolved.tally.cache_write,
                    resolved.tally.cache_read,
                    resolved.tally.output
                );
                support::hash(seed.as_bytes())
            });

            let record = AgentUsageRecord {
                timestamp,
                model,
                tally: resolved.tally,
                session_id: Some(format!("lmstudio:{path_text}")),
                session_name: Some(session_name.clone()),
                title: None,
                project: None,
                deduplication_id: Some(format!("lmstudio:{identity}")),
                provider: None,
                unclassified_tokens: resolved.unclassified,
                is_aggregate: false,
                is_partial: false,
            };
            if let Some(record) = support::structured(record) {
                records.push(record);
            }
        }
    }
    Read::from(records)
}

fn counts(usage: &Value) -> Resolved {
    let prompt = support::first(usage, PROMPT_KEYS);
    let completion = support::first(usage, COMPLETION_KEYS);
    let reported_total = support::first(usage, TOTAL_KEYS);
    let prompt_details = PROMPT_DETAIL_KEYS
        .iter()
        .find_map(|key| usage.get(*key).filter(|value| value.is_object()));
    let output_details = OUTPUT_DETAIL_KEYS
        .iter()
        .find_map(|key| usage.get(*key).filter(|value| value.is_object()));

    let cached = prompt_details
        .and_then(|details| support::first(details, &["cached_tokens"]))
        .or_else(|| support::first(usage, &["cached_tokens"]));
    let cache_creation = prompt_details
        .and_then(|details| support::first(details, &["cache_creation_input_tokens"]))
        .or_else(|| support::first(usage, &["cache_creation_input_tokens"]));
    let reasoning = output_details
        .and_then(|details| support::first(details, &["reasoning_tokens"]))
        .or_else(|| support::first(usage, &["reasoning_tokens"]));

    if prompt.is_none() && completion.is_none() {
        return match reported_total {
            Some(total) if total > 0 => Resolved {
                tally: TokenTally::default(),
                unclassified: total,
                any: true,
            },
            _ => Resolved {
                tally: TokenTally::default(),
                unclassified: 0,
                any: false,
            },
        };
    }

    let prompt_tokens = prompt.unwrap_or_default();
    let completion_tokens = completion.unwrap_or_default();
    let cache_read = cached.unwrap_or_default().min(prompt_tokens);
    let cache_write = cache_creation
        .unwrap_or_default()
        .min(prompt_tokens.saturating_sub(cache_read).max(0));
    let reasoning_tokens = reasoning.unwrap_or_default().min(completion_tokens);
    let total = reported_total
        .unwrap_or_default()
        .max(prompt_tokens.saturating_add(completion_tokens));
    let input = total
        .saturating_sub(completion_tokens)
        .saturating_sub(cache_read)
        .saturating_sub(cache_write)
        .max(0);
    let tally = TokenTally {
        input,
        cache_write,
        cache_read,
        output: support::output(
            completion_tokens,
            reasoning_tokens,
            support::Reasoning::IncludedInOutput,
        ),
        ..Default::default()
    };
    Resolved {
        tally,
        unclassified: 0,
        any: true,
    }
}

fn char_at(text: &str, index: usize) -> Option<(char, usize)> {
    let character = text.get(index..)?.chars().next()?;
    Some((character, index.saturating_add(character.len_utf8())))
}

fn skip_whitespace(text: &str, mut index: usize) -> usize {
    while let Some((character, next)) = char_at(text, index) {
        if !character.is_whitespace() {
            break;
        }
        index = next;
    }
    index
}

fn usage_block(text: &str, after_key: usize) -> Option<(&str, usize)> {
    let index = skip_whitespace(text, after_key);
    let (colon, index) = char_at(text, index)?;
    if colon != ':' {
        return None;
    }
    let index = skip_whitespace(text, index);
    let (open, index) = char_at(text, index)?;
    if open != '{' {
        return None;
    }
    let start = index.saturating_sub(open.len_utf8());
    let mut depth = 0i64;
    let mut in_string = false;
    let mut escaped = false;
    let mut cursor = start;
    while let Some((character, next)) = char_at(text, cursor) {
        if in_string {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_string = false;
            }
        } else if character == '"' {
            in_string = true;
        } else if character == '{' {
            depth = depth.saturating_add(1);
        } else if character == '}' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some((text.get(start..next)?, next));
            }
        }
        cursor = next;
    }
    None
}

fn preceding_start(text: &str, marker_start: usize) -> usize {
    let Some(prefix) = text.get(..marker_start) else {
        return marker_start;
    };
    let mut start = marker_start;
    let mut count = 0usize;
    for (index, _) in prefix.char_indices().rev() {
        if count == 4096 {
            break;
        }
        start = index;
        count = count.saturating_add(1);
    }
    start
}

fn last_capture(pattern: &str, text: &str) -> Option<String> {
    let regex = Regex::new(pattern).ok()?;
    let captures = regex.captures_iter(text).last()?;
    let captured = captures.get(1)?.as_str();
    support::non_blank(captured).map(str::to_owned)
}

fn log_timestamp(text: &str) -> Option<Instant> {
    let raw = last_capture(TIME_PATTERN, text)?;
    let normalized = raw.replace('T', " ");
    let naive = chrono::NaiveDateTime::parse_from_str(&normalized, "%Y-%m-%d %H:%M:%S").ok()?;
    let local = chrono::Local.from_local_datetime(&naive).earliest()?;
    Some(local.with_timezone(&chrono::Utc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_blocks() {
        let usage = serde_json::json!({
            "prompt_tokens": 100,
            "completion_tokens": 40,
            "total_tokens": 140,
            "prompt_tokens_details": {"cached_tokens": 30, "cache_creation_input_tokens": 10},
            "output_tokens_details": {"reasoning_tokens": 8}
        });
        let resolved = counts(&usage);
        assert!(resolved.any);
        assert_eq!(
            resolved.tally,
            TokenTally {
                input: 60,
                cache_write: 10,
                cache_read: 30,
                output: 40,
                ..Default::default()
            }
        );
        let bare = counts(&serde_json::json!({"total_tokens": 77}));
        assert!(bare.any);
        assert_eq!(bare.unclassified, 77);
        assert_eq!(bare.tally, TokenTally::default());

        let text = "{ \"usage\": { \"prompt_tokens\": 1 } }";
        let marker = text.find("\"usage\"").unwrap_or_default() + "\"usage\"".len();
        let (block, end) = usage_block(text, marker).unwrap_or(("", 0));
        assert_eq!(block, "{ \"prompt_tokens\": 1 }");
        assert_eq!(text.get(end..), Some(" }"));
    }
}

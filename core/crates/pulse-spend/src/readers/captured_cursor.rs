//! Cursor's dashboard export cache in its JSON and legacy CSV shapes.
use crate::{
    AgentUsageRecord, Read, Reader, Records, TokenTally,
    support::{self, count, csv_rows, digest, files, json, non_blank, reconcile, text, timestamp},
};
use chrono::{DateTime, NaiveDate, NaiveDateTime};
use pulse_engine::Instant;
use pulse_platform::Env;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    path::{Path, PathBuf},
};

fn is_swift_space(c: char) -> bool {
    c.is_whitespace()
        && !matches!(
            c,
            '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
        )
}

fn trim_space(s: &str) -> &str {
    s.trim_matches(is_swift_space)
}

fn stem(name: &str) -> &str {
    Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name)
}

fn is_candidate(name: &str) -> bool {
    let extension = Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_lowercase();
    if extension != "json" && extension != "csv" {
        return false;
    }
    !stem(name).to_lowercase().starts_with("usage.backup")
}

fn scope(name: &str) -> String {
    let stem = stem(name);
    let parts: Vec<&str> = stem.split('.').collect();
    if parts
        .first()
        .is_some_and(|first| first.to_lowercase() == "usage")
    {
        if parts.len() >= 2
            && let Some(account) = parts.get(1).and_then(|part| support::slug(part))
        {
            return format!("account:{account}");
        }
        return "account:active".to_owned();
    }
    "import".to_owned()
}

fn milliseconds(at: &Instant) -> i64 {
    let raw = at.timestamp() as f64 * 1000.0 + f64::from(at.timestamp_subsec_nanos()) / 1_000_000.0;
    raw.round() as i64
}

fn signature(record: &AgentUsageRecord) -> String {
    format!(
        "{}:{}:{}:{}:{}:{}:{}",
        record.session_id.as_deref().unwrap_or_default(),
        milliseconds(&record.timestamp),
        record.model,
        record.tally.input,
        record.tally.cache_write,
        record.tally.cache_read,
        record.tally.output
    )
}

fn replay_distinct(fs: &dyn pulse_platform::Files, mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    let mut seen = HashSet::new();
    let mut distinct = Vec::new();
    for path in paths {
        let Some(data) = fs.read(&path) else {
            continue;
        };
        if seen.insert(digest(&data)) {
            distinct.push(path);
        }
    }
    distinct
}

fn json_records(
    fs: &dyn pulse_platform::Files,
    path: &Path,
    account: &str,
) -> Option<Vec<AgentUsageRecord>> {
    let Value::Object(root) = json(fs, path)? else {
        return None;
    };
    let Value::Array(events) = root.get("usageEventsDisplay")? else {
        return None;
    };
    if !events.iter().all(Value::is_object) {
        return None;
    }
    let mut records = Vec::new();
    for event in events {
        let Some(model) = event.get("model").and_then(text) else {
            continue;
        };
        let Some(at) = event
            .get("timestamp")
            .and_then(|v| timestamp(v, true))
            .filter(|at| *at > Instant::UNIX_EPOCH)
        else {
            continue;
        };
        let usage = event.get("tokenUsage").filter(|v| v.is_object());
        let field = |key: &str| usage.and_then(|v| v.get(key)).and_then(count).unwrap_or(0);
        let tally = TokenTally {
            input: field("inputTokens"),
            cache_write: field("cacheWriteTokens"),
            cache_read: field("cacheReadTokens"),
            output: field("outputTokens"),
            ..Default::default()
        };
        if tally.total() <= 0 {
            continue;
        }
        let session_id = event
            .get("conversationId")
            .and_then(text)
            .map(|conversation| format!("cursor:{account}:{conversation}"));
        records.push(AgentUsageRecord {
            timestamp: at,
            model: model.to_owned(),
            tally,
            session_id,
            ..Default::default()
        });
    }
    Some(records)
}

fn csv_count(raw: &str) -> i64 {
    count(&Value::String(raw.replace(',', ""))).unwrap_or(0)
}

fn csv_date(clock: &dyn pulse_platform::Clock, raw: &str) -> Option<Instant> {
    if let Some(at) = timestamp(&Value::String(raw.to_owned()), false) {
        return Some(at);
    }
    let trimmed = trim_space(raw);
    if let Ok(at) = DateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S%z") {
        return Some(at.to_utc());
    }
    if let Ok(at) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        return clock.local_instant(at);
    }
    if let Ok(day) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return day
            .and_hms_opt(0, 0, 0)
            .and_then(|at| clock.local_instant(at));
    }
    None
}

fn csv_records(
    fs: &dyn pulse_platform::Files,
    clock: &dyn pulse_platform::Clock,
    path: &Path,
    account: &str,
) -> Option<Vec<AgentUsageRecord>> {
    let data = fs.read(path)?;
    let text = String::from_utf8_lossy(&data);
    let rows: Vec<Vec<String>> = csv_rows(&text)
        .into_iter()
        .filter(|row| row.iter().any(|field| !trim_space(field).is_empty()))
        .collect();

    let header_index = rows.iter().position(|row| {
        let names: Vec<String> = row
            .iter()
            .map(|field| trim_space(field).to_lowercase())
            .collect();
        names.iter().any(|name| name == "date") && names.iter().any(|name| name == "model")
    })?;
    let header: Vec<String> = rows
        .get(header_index)?
        .iter()
        .map(|field| trim_space(field).to_lowercase())
        .collect();
    let column = |name: &str| header.iter().position(|field| field == name);

    let date_column = column("date")?;
    let model_column = column("model")?;
    let input_column = column("input (w/o cache write)")?;
    let cache_write_column = column("input (w/ cache write)")?;
    let cache_read_column = column("cache read")?;
    let output_column = column("output tokens")?;
    let cloud_column = column("cloud agent id");
    let widest = [
        date_column,
        model_column,
        input_column,
        cache_write_column,
        cache_read_column,
        output_column,
    ]
    .into_iter()
    .max()
    .unwrap_or(0);

    let mut records = Vec::new();
    for row in rows.iter().skip(header_index + 1) {
        if row.len() <= widest {
            continue;
        }
        let Some(raw_date) = row.get(date_column).map(|cell| trim_space(cell)) else {
            continue;
        };
        let Some(at) = csv_date(clock, raw_date).filter(|at| *at > Instant::UNIX_EPOCH) else {
            continue;
        };
        let Some(model) = row.get(model_column).and_then(|cell| non_blank(cell)) else {
            continue;
        };
        let cell = |column: usize| row.get(column).map_or(0, |value| csv_count(value));
        let tally = TokenTally {
            input: cell(input_column),
            cache_write: cell(cache_write_column),
            cache_read: cell(cache_read_column),
            output: cell(output_column),
            ..Default::default()
        };
        if tally.total() <= 0 {
            continue;
        }
        let session_id = cloud_column
            .filter(|column| *column < row.len())
            .and_then(|column| row.get(column))
            .and_then(|cloud| non_blank(cloud))
            .map(|cloud| format!("cursor:{account}:cloud:{cloud}"));
        records.push(AgentUsageRecord {
            timestamp: at,
            model: model.to_owned(),
            tally,
            session_id,
            is_aggregate: true,
            ..Default::default()
        });
    }
    Some(records)
}

fn range(records: &[AgentUsageRecord]) -> Option<(Instant, Instant)> {
    let first = records.iter().map(|r| r.timestamp).min()?;
    let last = records.iter().map(|r| r.timestamp).max()?;
    Some((first, last))
}

fn scope_records(
    fs: &dyn pulse_platform::Files,
    clock: &dyn pulse_platform::Clock,
    account: Option<&str>,
    json_files: Vec<PathBuf>,
    csv_files: Vec<PathBuf>,
) -> Vec<AgentUsageRecord> {
    let json_files = replay_distinct(fs, json_files);
    let csv_files = replay_distinct(fs, csv_files);
    let label = account.unwrap_or("unscoped");

    let mut json_per_file = Vec::new();
    for file in &json_files {
        if let Some(parsed) = json_records(fs, file, label) {
            json_per_file.push(parsed);
        }
    }
    let mut csv_per_file = Vec::new();
    for file in &csv_files {
        if let Some(parsed) = csv_records(fs, clock, file, label) {
            csv_per_file.push(parsed);
        }
    }
    let (json_lane, json_overlapped) = reconcile(&json_per_file, signature);
    let (csv_lane, csv_overlapped) = reconcile(&csv_per_file, signature);

    let mut chosen = Vec::new();
    let mut partial = json_overlapped || csv_overlapped;
    if !json_lane.is_empty() {
        chosen.extend(json_lane.iter().cloned());
        if let Some((first, last)) = range(&json_lane) {
            let mut inside = 0;
            for record in &csv_lane {
                if record.timestamp < first || record.timestamp > last {
                    chosen.push(record.clone());
                } else {
                    inside += 1;
                }
            }
            if inside > 0 {
                partial = true;
            }
        }
    } else {
        chosen.extend(csv_lane);
    }
    if account.is_none() {
        partial = true;
    }
    if partial {
        for record in &mut chosen {
            record.is_partial = true;
        }
    }
    chosen
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let fs = env.files.as_ref();
    let mut json_by_scope: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let mut csv_by_scope: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for path in files(fs, roots, &["json", "csv"], &[], &[]) {
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !is_candidate(name) {
            continue;
        }
        let key = scope(name);
        let extension = Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_lowercase();
        if extension == "json" {
            json_by_scope.entry(key).or_default().push(path);
        } else {
            csv_by_scope.entry(key).or_default().push(path);
        }
    }
    let scopes: BTreeSet<String> = json_by_scope
        .keys()
        .chain(csv_by_scope.keys())
        .cloned()
        .collect();
    let mut records = Vec::new();
    for key in scopes {
        let account = key.strip_prefix("account:").map(str::to_owned);
        records.extend(scope_records(
            fs,
            env.clock.as_ref(),
            account.as_deref(),
            json_by_scope.remove(&key).unwrap_or_default(),
            csv_by_scope.remove(&key).unwrap_or_default(),
        ));
    }
    records.into()
}

pub const READER: Reader = Reader {
    clients: &["cursor"],
    inputs: None,
    read: read as Records,
};

#[cfg(test)]
mod tests {
    use super::*;

    // CapturedUsageReadersTests.catalog, cursorAccountsStaySeparate
    #[test]
    fn scopes_and_candidates() {
        assert_eq!(scope("usage.json"), "account:active");
        assert_eq!(scope("usage.a.json"), "account:a");
        assert_eq!(scope("usage.My Account!.json"), "account:my-account");
        assert_eq!(scope("my-export.json"), "import");
        assert!(is_candidate("usage.csv"));
        assert!(!is_candidate("usage.backup.json"));
    }
}

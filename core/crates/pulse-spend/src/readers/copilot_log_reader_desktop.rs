//! Copilot's desktop SQLite database and its session-state sidecar.
//!
//! The database row is lifetime; `session-state/<id>/events.jsonl` writes a
//! `session.shutdown` snapshot of a rising tracker total each time a run ends.
//! Snapshots are differenced per model, capped by a per-row budget, and whatever
//! they leave unexplained is emitted once at `created_at`. Reasoning is not
//! added to output; a run or row that stated reasoning is marked partial.
use super::copilot_log_reader::{field_text, stable_hash};
use crate::{AgentUsageRecord, TokenTally, support};
use pulse_engine::Instant;
use pulse_platform::Files;
use rusqlite::{Row, types::ValueRef};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

struct RowData {
    id: String,
    title: Option<String>,
    model: Option<String>,
    input: i64,
    output: i64,
    cached: i64,
    reasoning: i64,
    created_at: Option<Instant>,
}

#[derive(Clone, Copy, Default)]
struct Counts {
    input: i64,
    output: i64,
    cache_read: i64,
    cache_write: i64,
    reasoning: i64,
}

impl Counts {
    fn counted(self) -> i64 {
        self.input
            .saturating_add(self.output)
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
    }
    fn omitted_reasoning(self) -> bool {
        self.reasoning > 0
    }
    fn add(&mut self, other: Counts) {
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
        self.reasoning = self.reasoning.saturating_add(other.reasoning);
    }
}

fn text_from_bytes(bytes: &[u8]) -> String {
    let bytes: Vec<u8> = bytes
        .iter()
        .copied()
        .take_while(|byte| *byte != 0)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn column_text(row: &Row<'_>, index: usize) -> Option<String> {
    match row.get_ref(index).ok()? {
        ValueRef::Null => None,
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => Some(value.to_string()),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => Some(text_from_bytes(bytes)),
    }
}

fn parse_int(text: &str) -> i64 {
    let trimmed = text.trim();
    if let Ok(value) = trimmed.parse::<i64>() {
        return value;
    }
    trimmed
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .map_or(0, |value| value as i64)
}

fn column_int(row: &Row<'_>, index: usize) -> Option<i64> {
    match row.get_ref(index).ok()? {
        ValueRef::Null => None,
        ValueRef::Integer(value) => Some(value),
        ValueRef::Real(value) => Some(value as i64),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => Some(parse_int(&text_from_bytes(bytes))),
    }
}

pub(super) fn records(fs: &dyn Files, database: &Path) -> Vec<AgentUsageRecord> {
    let sidecar = database
        .parent()
        .map(|parent| parent.join("session-state"))
        .unwrap_or_else(|| PathBuf::from("session-state"));
    let Some(db) = support::database(fs, database) else {
        return Vec::new();
    };
    let present = support::columns(&db, "sessions");
    if present.is_empty() {
        return Vec::new();
    }
    let columns = [
        "id",
        "title",
        "model",
        "total_input_tokens",
        "total_output_tokens",
        "total_cached_tokens",
        "total_reasoning_tokens",
        "created_at",
    ];
    let list = columns
        .iter()
        .map(|name| {
            if present.contains(*name) {
                *name
            } else {
                "NULL"
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("SELECT {list} FROM sessions");
    let Ok(mut statement) = db.prepare(&sql) else {
        return Vec::new();
    };
    let mut output = Vec::new();
    let Ok(mut rows) = statement.query([]) else {
        return output;
    };
    while let Ok(Some(row)) = rows.next() {
        let Some(id) = column_text(row, 0) else {
            continue;
        };
        let input = column_int(row, 3).filter(|value| *value >= 0).unwrap_or(0);
        let output_tokens = column_int(row, 4).filter(|value| *value >= 0).unwrap_or(0);
        let cached = column_int(row, 5).filter(|value| *value >= 0).unwrap_or(0);
        let reasoning = column_int(row, 6).filter(|value| *value >= 0).unwrap_or(0);
        if input <= 0 && output_tokens <= 0 && cached <= 0 && reasoning <= 0 {
            continue;
        }
        let title = column_text(row, 1);
        let model = column_text(row, 2)
            .as_deref()
            .and_then(support::non_blank)
            .map(str::to_owned);
        let created_at =
            column_text(row, 7).and_then(|text| support::flexible(&Value::String(text)));
        let data = RowData {
            id,
            title,
            model,
            input,
            output: output_tokens,
            cached,
            reasoning,
            created_at,
        };
        output.extend(read_row(fs, &data, &sidecar));
    }
    output
}

fn subtract(current: Counts, previous: Option<Counts>) -> Counts {
    let Some(previous) = previous else {
        return current;
    };
    Counts {
        input: current.input.saturating_sub(previous.input).max(0),
        output: current.output.saturating_sub(previous.output).max(0),
        cache_read: current
            .cache_read
            .saturating_sub(previous.cache_read)
            .max(0),
        cache_write: current
            .cache_write
            .saturating_sub(previous.cache_write)
            .max(0),
        reasoning: current.reasoning.saturating_sub(previous.reasoning).max(0),
    }
}

fn budget(delta: Counts, applied: Counts, row: &RowData) -> Counts {
    Counts {
        input: delta
            .input
            .min(row.input.saturating_sub(applied.input).max(0)),
        output: delta
            .output
            .min(row.output.saturating_sub(applied.output).max(0)),
        cache_read: delta
            .cache_read
            .min(row.cached.saturating_sub(applied.cache_read).max(0)),
        cache_write: delta.cache_write,
        reasoning: delta
            .reasoning
            .min(row.reasoning.saturating_sub(applied.reasoning).max(0)),
    }
}

fn residual(applied: Counts, row: &RowData) -> Counts {
    Counts {
        input: row.input.saturating_sub(applied.input).max(0),
        output: row.output.saturating_sub(applied.output).max(0),
        cache_read: row.cached.saturating_sub(applied.cache_read).max(0),
        cache_write: 0,
        reasoning: row.reasoning.saturating_sub(applied.reasoning).max(0),
    }
}

fn tally(counts: Counts) -> TokenTally {
    TokenTally {
        input: counts
            .input
            .saturating_sub(counts.cache_read)
            .saturating_sub(counts.cache_write)
            .max(0),
        cache_write: counts.cache_write,
        cache_read: counts.cache_read,
        output: support::output(counts.output, counts.reasoning, support::Reasoning::Unknown),
        ..Default::default()
    }
}

fn clamped(value: Option<&Value>) -> i64 {
    value.map_or(0, support::clamped_count)
}

fn usage(entry: &Value) -> Option<Counts> {
    let entry = entry.as_object()?;
    let usage = entry.get("usage")?.as_object()?;
    Some(Counts {
        input: clamped(usage.get("inputTokens")),
        output: clamped(usage.get("outputTokens")),
        cache_read: clamped(usage.get("cacheReadTokens")),
        cache_write: clamped(usage.get("cacheWriteTokens")),
        reasoning: clamped(usage.get("reasoningTokens")),
    })
}

fn workspace_of(event: &Value) -> Option<String> {
    let data = event.get("data").filter(|value| value.is_object());
    let context = data
        .and_then(|data| data.get("context"))
        .filter(|value| value.is_object());
    context.and_then(|context| field_text(context, "cwd"))
}

fn resolved_model(
    tracker: &str,
    data: Option<&Value>,
    tracked: Option<&str>,
    row_model: Option<&str>,
) -> String {
    if !tracker.is_empty() && tracker != "auto" {
        return tracker.to_owned();
    }
    if let Some(current) = data.and_then(|data| field_text(data, "currentModel")) {
        return current;
    }
    if let Some(tracked) = tracked {
        return tracked.to_owned();
    }
    if let Some(row_model) = row_model {
        return row_model.to_owned();
    }
    "auto".into()
}

fn event_timestamp(event: &Value) -> Option<Instant> {
    if let Some(at) = event.get("timestamp").and_then(support::flexible) {
        return Some(at);
    }
    let data = event.get("data").filter(|value| value.is_object());
    data.and_then(|data| data.get("timestamp"))
        .and_then(support::flexible)
}

fn escape_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch < '\u{20}' => out.push_str(&format!("\\u{:04x}", u32::from(ch))),
            ch => out.push(ch),
        }
    }
    out.push('"');
}

fn json_number(number: &serde_json::Number, out: &mut String) {
    if let Some(value) = number.as_i64() {
        out.push_str(&value.to_string());
    } else if let Some(value) = number.as_u64() {
        out.push_str(&value.to_string());
    } else if let Some(value) = number.as_f64() {
        if value == 0.0 {
            out.push('0');
        } else if value.fract() == 0.0 && value.abs() < 1e15 {
            out.push_str(&(value as i64).to_string());
        } else {
            let rendered = format!("{value}");
            out.push_str(&rendered);
        }
    }
}

fn swift_json(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => json_number(number, out),
        Value::String(text) => escape_string(text, out),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                swift_json(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|lhs, rhs| lhs.0.cmp(rhs.0));
            out.push('{');
            for (index, (key, item)) in entries.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                escape_string(key, out);
                out.push(':');
                swift_json(item, out);
            }
            out.push('}');
        }
    }
}

fn event_identity(event: &Value, index: usize) -> String {
    if let Some(id) = field_text(event, "id") {
        return id;
    }
    let mut text = String::new();
    swift_json(event, &mut text);
    let hash = stable_hash(&text);
    if hash.is_empty() {
        format!("idx-{index}")
    } else {
        hash
    }
}

fn read_row(fs: &dyn Files, row: &RowData, sidecar_root: &Path) -> Vec<AgentUsageRecord> {
    let events_path = sidecar_root.join(&row.id).join("events.jsonl");
    let data = fs.read(&events_path).unwrap_or_default();
    let events: Vec<Value> = support::json_lines(&data).collect();

    let mut running: BTreeMap<String, Counts> = BTreeMap::new();
    let mut applied = Counts::default();
    let mut tracked_model = row.model.clone();
    let mut workspace: Option<String> = None;
    let mut opened_with_start = false;
    let mut saw_first = false;
    let mut records: Vec<AgentUsageRecord> = Vec::new();

    for (index, event) in events.iter().enumerate() {
        let kind = field_text(event, "type");
        if !saw_first {
            saw_first = true;
            opened_with_start = kind.as_deref() == Some("session.start");
        }
        match kind.as_deref() {
            Some("session.start") => {
                if let Some(cwd) = workspace_of(event) {
                    workspace = Some(cwd);
                }
            }
            Some("session.model_change") => {
                let data = event.get("data").filter(|value| value.is_object());
                if let Some(next) = data.and_then(|data| field_text(data, "newModel")) {
                    if next != "auto" {
                        tracked_model = Some(next);
                    }
                }
            }
            Some("session.shutdown") => {
                let Some(timestamp) = event_timestamp(event) else {
                    continue;
                };
                let data = event.get("data").filter(|value| value.is_object());
                let metrics = data
                    .and_then(|data| data.get("modelMetrics"))
                    .and_then(Value::as_object);
                let identity = event_identity(event, index);
                let Some(metrics) = metrics else {
                    continue;
                };
                let mut entries: Vec<(&String, &Value)> = metrics.iter().collect();
                entries.sort_by(|lhs, rhs| lhs.0.cmp(rhs.0));
                for (tracker, entry) in entries {
                    let Some(current) = usage(entry) else {
                        continue;
                    };
                    let model = resolved_model(
                        tracker,
                        data,
                        tracked_model.as_deref(),
                        row.model.as_deref(),
                    );
                    let previous = running.get(&model).copied();
                    let delta = subtract(current, previous);
                    running.insert(model.clone(), current);
                    if previous.is_none() && !opened_with_start {
                        continue;
                    }
                    let budgeted = budget(delta, applied, row);
                    applied.add(budgeted);
                    if budgeted.counted() <= 0 {
                        continue;
                    }
                    let Some(record) = support::structured(AgentUsageRecord {
                        timestamp,
                        model: model.clone(),
                        tally: tally(budgeted),
                        session_id: Some(row.id.clone()),
                        session_name: None,
                        title: row.title.clone(),
                        project: workspace.clone(),
                        deduplication_id: Some(format!(
                            "copilot-desktop:{}:shutdown:{}:{}",
                            row.id, identity, model
                        )),
                        provider: None,
                        unclassified_tokens: 0,
                        is_aggregate: true,
                        is_partial: delta.omitted_reasoning(),
                    }) else {
                        continue;
                    };
                    records.push(record);
                }
            }
            _ => {}
        }
    }

    let remainder = residual(applied, row);
    if remainder.counted() > 0 {
        if let Some(created_at) = row.created_at {
            let model = row
                .model
                .clone()
                .or_else(|| tracked_model.clone())
                .unwrap_or_else(|| "auto".to_owned());
            if let Some(record) = support::structured(AgentUsageRecord {
                timestamp: created_at,
                model,
                tally: tally(remainder),
                session_id: Some(row.id.clone()),
                session_name: None,
                title: row.title.clone(),
                project: workspace,
                deduplication_id: Some(format!("copilot-desktop:{}:row", row.id)),
                provider: None,
                unclassified_tokens: 0,
                is_aggregate: true,
                is_partial: remainder.omitted_reasoning(),
            }) {
                records.push(record);
            }
        }
    }
    records
}

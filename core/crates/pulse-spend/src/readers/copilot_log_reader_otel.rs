//! Copilot's file-exported OpenTelemetry JSONL.
//!
//! A usage line does not always carry its own model, session or agent; those
//! can arrive on another line sharing the `trace_id`, sometimes after it. The
//! file is read into memory, context is resolved per trace, and four record
//! kinds are resolved in priority order: chat span, inference log, agent-turn
//! log, agent-summary span.
use super::copilot_log_reader::{agent_label, field_text, value_count, value_text};
use crate::{AgentUsageRecord, support};
use pulse_engine::{Instant, swift_date};
use pulse_platform::Files;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Lane {
    ChatSpan,
    InferenceLog,
    AgentTurnLog,
    AgentSummarySpan,
}

impl Lane {
    fn raw(self) -> u8 {
        match self {
            Lane::ChatSpan => 0,
            Lane::InferenceLog => 1,
            Lane::AgentTurnLog => 2,
            Lane::AgentSummarySpan => 3,
        }
    }
}

const ALL_LANES: [Lane; 4] = [
    Lane::ChatSpan,
    Lane::InferenceLog,
    Lane::AgentTurnLog,
    Lane::AgentSummarySpan,
];

#[derive(Clone, Default)]
struct Context {
    model: Option<String>,
    session: Option<String>,
    response: Option<String>,
    agent: Option<String>,
}

#[derive(Clone)]
struct Candidate {
    lane: Lane,
    key: String,
    timestamp: Instant,
    model: String,
    session_id: Option<String>,
    agent: Option<String>,
    tally: crate::TokenTally,
    unclassified: i64,
    trace: Option<String>,
    response: Option<String>,
    is_partial: bool,
}

impl Candidate {
    fn merge(&mut self, other: &Candidate) {
        self.tally = crate::TokenTally {
            input: self.tally.input.max(other.tally.input),
            cache_write: self.tally.cache_write.max(other.tally.cache_write),
            cache_read: self.tally.cache_read.max(other.tally.cache_read),
            output: self.tally.output.max(other.tally.output),
            ..Default::default()
        };
        self.unclassified = self.unclassified.max(other.unclassified);
        self.is_partial |= other.is_partial;
    }
}

fn attributes(row: &Value) -> Option<&Value> {
    row.get("attributes").filter(|value| value.is_object())
}

fn attribute<'a>(attributes: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    attributes?.get(key)
}

fn valid_id(value: Option<String>) -> Option<String> {
    let value = value?;
    if value.is_empty() || value.chars().all(|c| c == '0') {
        None
    } else {
        Some(value)
    }
}

fn identification(row: &Value) -> (Option<String>, Option<String>) {
    let nested = row.get("spanContext").filter(|value| value.is_object());
    let trace = valid_id(
        value_text(row.get("traceId"))
            .or_else(|| value_text(nested.and_then(|value| value.get("traceId")))),
    );
    let span = valid_id(
        value_text(row.get("spanId"))
            .or_else(|| value_text(nested.and_then(|value| value.get("spanId")))),
    );
    (trace, span)
}

fn has_span_shape(row: &Value) -> bool {
    let identity = identification(row);
    if identity.0.is_some() || identity.1.is_some() {
        return true;
    }
    ["startTime", "endTime", "duration", "kind"]
        .iter()
        .any(|key| row.get(*key).is_some())
}

fn body_starts_with(row: &Value, prefix: &str) -> bool {
    ["body", "_body"]
        .iter()
        .any(|key| field_text(row, key).is_some_and(|text| text.starts_with(prefix)))
}

fn lane(row: &Value) -> Option<Lane> {
    let attrs = attributes(row);
    let kind = field_text(row, "type");
    let name = field_text(row, "name");
    let operation = value_text(attribute(attrs, "gen_ai.operation.name"));
    let is_span = kind.as_deref() == Some("span")
        || (kind.is_none() && name.is_some() && has_span_shape(row));
    if !is_span {
        let event_name = value_text(attribute(attrs, "event.name"));
        if event_name.as_deref() == Some("gen_ai.client.inference.operation.details")
            || body_starts_with(row, "GenAI inference:")
        {
            return Some(Lane::InferenceLog);
        }
        if event_name.as_deref() == Some("copilot_chat.agent.turn")
            || body_starts_with(row, "copilot_chat.agent.turn")
        {
            return Some(Lane::AgentTurnLog);
        }
        return None;
    }
    if operation.as_deref() == Some("chat")
        || name
            .as_deref()
            .is_some_and(|name| name.starts_with("chat "))
    {
        return Some(Lane::ChatSpan);
    }
    if operation.as_deref() == Some("invoke_agent")
        || name
            .as_deref()
            .is_some_and(|name| name.starts_with("invoke_agent "))
    {
        return Some(Lane::AgentSummarySpan);
    }
    None
}

fn model(attrs: Option<&Value>) -> Option<String> {
    value_text(attribute(attrs, "gen_ai.response.model"))
        .or_else(|| value_text(attribute(attrs, "gen_ai.request.model")))
}

fn session(attrs: Option<&Value>) -> Option<String> {
    const KEYS: [&str; 6] = [
        "gen_ai.conversation.id",
        "copilot_chat.session_id",
        "copilot_chat.chat_session_id",
        "session.id",
        "github.copilot.interaction_id",
        "gen_ai.response.id",
    ];
    KEYS.iter()
        .find_map(|key| value_text(attribute(attrs, key)))
}

fn trace_context(rows: &[Value]) -> BTreeMap<String, Context> {
    let mut contexts: BTreeMap<String, Context> = BTreeMap::new();
    for row in rows {
        let Some(trace) = identification(row).0 else {
            continue;
        };
        let attrs = attributes(row);
        let entry = contexts.entry(trace).or_default();
        if entry.model.is_none() {
            entry.model = model(attrs);
        }
        if entry.session.is_none() {
            entry.session = session(attrs);
        }
        if entry.response.is_none() {
            entry.response = value_text(attribute(attrs, "gen_ai.response.id"));
        }
        if entry.agent.is_none() {
            entry.agent = value_text(attribute(attrs, "gen_ai.agent.id"));
        }
    }
    contexts
}

fn first_positive(attrs: Option<&Value>, keys: &[&str]) -> i64 {
    for key in keys {
        if let Some(value) = attribute(attrs, key).and_then(support::count) {
            if value > 0 {
                return value;
            }
        }
    }
    0
}

fn counts(attrs: Option<&Value>) -> (crate::TokenTally, i64) {
    let input = attribute(attrs, "gen_ai.usage.input_tokens")
        .and_then(support::count)
        .unwrap_or(0);
    let output = attribute(attrs, "gen_ai.usage.output_tokens")
        .and_then(support::count)
        .unwrap_or(0);
    let cache_read = first_positive(
        attrs,
        &[
            "gen_ai.usage.cache_read.input_tokens",
            "gen_ai.usage.cache_read_input_tokens",
        ],
    );
    let cache_write = first_positive(
        attrs,
        &[
            "gen_ai.usage.cache_write.input_tokens",
            "gen_ai.usage.cache_creation.input_tokens",
            "gen_ai.usage.cache_write_input_tokens",
            "gen_ai.usage.cache_creation_input_tokens",
        ],
    );
    let reasoning = first_positive(
        attrs,
        &[
            "gen_ai.usage.reasoning.output_tokens",
            "gen_ai.usage.reasoning_tokens",
        ],
    );
    let names_a_kind =
        input > 0 || output > 0 || cache_read > 0 || cache_write > 0 || reasoning > 0;
    if !names_a_kind {
        let total = [
            "gen_ai.usage.total_tokens",
            "gen_ai.usage.total.tokens",
            "total_tokens",
        ]
        .iter()
        .find_map(|key| attribute(attrs, key).and_then(support::count));
        return (
            crate::TokenTally::default(),
            total.map(|value| value.max(0)).unwrap_or(0),
        );
    }
    let fresh_input = (input - cache_read.min(input)).max(0);
    let folded_output = if output > 0 { output } else { reasoning };
    (
        crate::TokenTally {
            input: fresh_input,
            cache_write,
            cache_read,
            output: folded_output,
            ..Default::default()
        },
        0,
    )
}

fn text_value(value: Option<&Value>) -> Option<String> {
    if let Some(text) = value_text(value) {
        return Some(text);
    }
    value_count(value).map(|number| number.to_string())
}

fn instant_seconds(at: Instant) -> f64 {
    at.timestamp() as f64 + f64::from(at.timestamp_subsec_nanos()) / 1e9
}

fn add_seconds(at: Instant, delta: f64) -> Option<Instant> {
    swift_date::unix(instant_seconds(at) + delta)
}

fn duration(row: &Value) -> Option<f64> {
    let value = row.get("duration")?;
    if let Some(milliseconds) = support::count(value) {
        return Some(milliseconds as f64 / 1000.0);
    }
    if value.is_object() {
        let start = value
            .get("startTime")
            .and_then(|value| support::timestamp(value, false));
        let end = value
            .get("endTime")
            .and_then(|value| support::timestamp(value, false));
        if let (Some(start), Some(end)) = (start, end) {
            return Some(instant_seconds(end) - instant_seconds(start));
        }
    }
    None
}

fn timestamp(row: &Value) -> Option<Instant> {
    if let Some(value) = row.get("startTime") {
        if let Some(at) = support::timestamp(value, false) {
            return Some(at);
        }
    }
    if let Some(value) = row.get("endTime") {
        if let Some(end) = support::timestamp(value, false) {
            if let Some(span) = duration(row) {
                return add_seconds(end, -span);
            }
            return Some(end);
        }
    }
    for key in ["hrTime", "_hrTime"] {
        if let Some(pair) = row.get(key).and_then(Value::as_array) {
            if !pair.is_empty() {
                if let Some(seconds) = pair.first().and_then(support::count) {
                    let nanos = pair.get(1).and_then(support::count).unwrap_or(0);
                    if let Some(at) =
                        swift_date::unix(seconds as f64 + nanos as f64 / 1_000_000_000.0)
                    {
                        return Some(at);
                    }
                }
            }
        }
    }
    for key in ["time", "timestamp", "observedTimestamp"] {
        if let Some(value) = row.get(key) {
            if let Some(at) = support::timestamp(value, false) {
                return Some(at);
            }
        }
    }
    if let Some(nanos) = row.get("timeUnixNano").and_then(support::count) {
        return swift_date::unix(nanos as f64 / 1_000_000_000.0);
    }
    None
}

fn dedup_key(
    lane: Lane,
    identity: &(Option<String>, Option<String>),
    session: Option<&str>,
    response: Option<&str>,
    index: usize,
    turn: Option<&str>,
    ordinal: usize,
) -> String {
    match lane {
        Lane::ChatSpan | Lane::AgentSummarySpan => {
            if let (Some(trace), Some(span)) = (identity.0.as_deref(), identity.1.as_deref()) {
                return format!("{trace}:{span}");
            }
            if let (Some(session), Some(span)) = (session, identity.1.as_deref()) {
                return format!("span:{session}:{span}");
            }
            format!("span-unnamed:{ordinal}")
        }
        Lane::InferenceLog => {
            if let (Some(trace), Some(span)) = (identity.0.as_deref(), identity.1.as_deref()) {
                return format!("log:{trace}:{span}");
            }
            if let Some(response) = response {
                return format!("log-response:{response}");
            }
            format!("log-unnamed:{ordinal}")
        }
        Lane::AgentTurnLog => {
            if let Some(trace) = identity.0.as_deref() {
                let turn = match turn {
                    Some(turn) => turn.to_owned(),
                    None => format!("idx-{index}"),
                };
                return format!("agent-turn:{trace}:{turn}");
            }
            format!("agent-turn-unnamed:{ordinal}")
        }
    }
}

fn candidate(
    row: &Value,
    index: usize,
    contexts: &BTreeMap<String, Context>,
    ordinal: usize,
) -> Option<Candidate> {
    let lane = lane(row)?;
    let attrs = attributes(row);
    let identity = identification(row);
    let shared = identity.0.as_ref().and_then(|trace| contexts.get(trace));

    let timestamp = timestamp(row)?;
    let session = session(attrs).or_else(|| shared.and_then(|context| context.session.clone()));
    let response = value_text(attribute(attrs, "gen_ai.response.id"))
        .or_else(|| shared.and_then(|context| context.response.clone()));
    let model = model(attrs).or_else(|| shared.and_then(|context| context.model.clone()))?;
    let agent = value_text(attribute(attrs, "gen_ai.agent.id"))
        .or_else(|| shared.and_then(|context| context.agent.clone()));

    let (tally, unclassified) = counts(attrs);
    if tally.total() <= 0 && unclassified <= 0 {
        return None;
    }
    let turn = text_value(attribute(attrs, "turn.index"))
        .or_else(|| text_value(attribute(attrs, "copilot_chat.turn.index")));
    let key = dedup_key(
        lane,
        &identity,
        session.as_deref(),
        response.as_deref(),
        index,
        turn.as_deref(),
        ordinal,
    );
    let is_partial = identity.0.is_none() && response.is_none();
    Some(Candidate {
        lane,
        key,
        timestamp,
        model,
        session_id: session,
        agent,
        tally,
        unclassified,
        trace: identity.0,
        response,
        is_partial,
    })
}

pub fn records(fs: &dyn Files, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let mut candidates: Vec<Candidate> = Vec::new();
    for file in support::files(fs, roots, &["jsonl"], &[], &[]) {
        let Some(data) = fs.read(&file) else {
            continue;
        };
        let rows: Vec<Value> = support::json_lines(&data).collect();
        let context = trace_context(&rows);
        for (index, row) in rows.iter().enumerate() {
            if let Some(next) = candidate(row, index, &context, candidates.len()) {
                candidates.push(next);
            }
        }
    }
    resolve(candidates)
}

fn resolve(candidates: Vec<Candidate>) -> Vec<AgentUsageRecord> {
    let mut by_key: BTreeMap<String, Candidate> = BTreeMap::new();
    for candidate in candidates {
        if let Some(existing) = by_key.get_mut(&candidate.key) {
            existing.merge(&candidate);
        } else {
            by_key.insert(candidate.key.clone(), candidate);
        }
    }

    let deduped: Vec<Candidate> = by_key.into_values().collect();
    let mut traces: BTreeMap<u8, HashSet<String>> = BTreeMap::new();
    let mut responses: BTreeMap<u8, HashSet<String>> = BTreeMap::new();
    for candidate in &deduped {
        if let Some(trace) = &candidate.trace {
            traces
                .entry(candidate.lane.raw())
                .or_default()
                .insert(trace.clone());
        }
        if let Some(response) = &candidate.response {
            responses
                .entry(candidate.lane.raw())
                .or_default()
                .insert(response.clone());
        }
    }

    let mut kept: Vec<Candidate> = Vec::new();
    for candidate in deduped {
        let suppressed = ALL_LANES.iter().any(|higher| {
            if higher.raw() >= candidate.lane.raw() {
                return false;
            }
            if let Some(trace) = &candidate.trace {
                if traces
                    .get(&higher.raw())
                    .is_some_and(|set| set.contains(trace))
                {
                    return true;
                }
            }
            if let Some(response) = &candidate.response {
                if responses
                    .get(&higher.raw())
                    .is_some_and(|set| set.contains(response))
                {
                    return true;
                }
            }
            false
        });
        if !suppressed {
            kept.push(candidate);
        }
    }

    kept.into_iter()
        .filter_map(|candidate| {
            support::structured(AgentUsageRecord {
                timestamp: candidate.timestamp,
                model: candidate.model,
                tally: candidate.tally,
                session_id: candidate.session_id,
                session_name: agent_label(candidate.agent.as_deref()),
                title: None,
                project: None,
                deduplication_id: Some(format!("copilot-otel:{}", candidate.key)),
                provider: None,
                unclassified_tokens: candidate.unclassified,
                is_aggregate: false,
                is_partial: candidate.is_partial,
            })
        })
        .collect()
}

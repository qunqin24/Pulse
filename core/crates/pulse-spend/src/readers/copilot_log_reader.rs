//! Copilot's three independent stores, read as one client id.
//!
//! OTEL is collected first and is the authority for every session it names.
//! Desktop rows are read before filtering so a lifetime total larger than what
//! OTEL recorded can mark the OTEL records partial. VS Code requests are
//! dropped when their identity or `(session, timestamp)` pair is already in the
//! earlier lanes.
use super::{
    copilot_log_reader_desktop as desktop, copilot_log_reader_otel as otel,
    copilot_log_reader_vscode as vscode,
};
use crate::{AgentUsageRecord, Environment, Read, support};
use pulse_engine::Instant;
use pulse_platform::Env;
use serde_json::Value;
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

pub const READER: crate::Reader = crate::Reader {
    clients: &["copilot"],
    inputs: Some(inputs),
    read,
};

fn inputs(env: &Env, client: &str, environment: &Environment) -> Vec<PathBuf> {
    if client != "copilot" {
        return Vec::new();
    }
    let home = env.paths.home();
    // `COPILOT_HOME`, honoured on Windows only: the Swift reader has no such rule.
    let moved = env.paths.roaming_data().and(env.paths.config("copilot"));
    let copilot = moved.map_or_else(|| home.join(".copilot"), PathBuf::from);
    let mut roots = vec![
        copilot.join("otel"),
        copilot.join("data.db"),
        copilot.join("session-state"),
        crate::paths::application_support(home).join("Code/User/workspaceStorage"),
        home.join(".config/Code/User/workspaceStorage"),
        home.join("AppData/Roaming/Code/User/workspaceStorage"),
    ];
    if let Some(app_data) = environment.get("APPDATA").filter(|value| !value.is_empty()) {
        roots.push(PathBuf::from(app_data).join("Code/User/workspaceStorage"));
    }
    roots
}

fn name(path: &Path) -> Option<&str> {
    path.file_name().and_then(|name| name.to_str())
}

fn parent_name(path: &Path) -> Option<&str> {
    path.parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
}

fn read(env: &Env, client: &str, roots: &[PathBuf]) -> Read {
    if client != "copilot" {
        return Read::default();
    }
    let fs = env.files.as_ref();

    let otel_roots: Vec<PathBuf> = roots
        .iter()
        .filter(|path| name(path) == Some("otel"))
        .cloned()
        .collect();
    let mut otel = otel::records(fs, &otel_roots);

    let mut desktop_records = Vec::new();
    for database in roots.iter().filter(|path| name(path) == Some("data.db")) {
        desktop_records.extend(desktop::records(fs, database));
    }

    let desktop_totals = totals(&desktop_records);
    let otel_totals = totals(&otel);
    let desktop_partial: HashSet<String> = desktop_records
        .iter()
        .filter(|record| record.is_partial)
        .filter_map(|record| record.session_id.clone())
        .collect();
    let mut partly_covered: HashSet<String> = otel_totals
        .iter()
        .filter(|(session, tokens)| {
            desktop_totals
                .get(*session)
                .is_some_and(|lifetime| lifetime > *tokens)
        })
        .map(|(session, _)| session.clone())
        .collect();
    partly_covered.extend(desktop_partial);
    if !partly_covered.is_empty() {
        for record in &mut otel {
            if record
                .session_id
                .as_ref()
                .is_some_and(|session| partly_covered.contains(session))
            {
                record.is_partial = true;
            }
        }
    }

    let otel_sessions: HashSet<String> = otel
        .iter()
        .filter_map(|record| record.session_id.clone())
        .collect();
    let mut accumulated = otel;
    accumulated.extend(desktop_records.into_iter().filter(|record| {
        record
            .session_id
            .as_ref()
            .is_none_or(|session| !otel_sessions.contains(session))
    }));

    let identities: HashSet<String> = accumulated
        .iter()
        .filter_map(|record| record.deduplication_id.clone())
        .collect();
    let instants: HashSet<(String, Instant)> = accumulated
        .iter()
        .filter_map(|record| {
            record
                .session_id
                .as_ref()
                .map(|session| (session.clone(), record.timestamp))
        })
        .collect();

    let vscode_roots: Vec<PathBuf> = roots
        .iter()
        .filter(|path| name(path) == Some("workspaceStorage") && parent_name(path) == Some("User"))
        .cloned()
        .collect();
    let mut vscode = vscode::records(fs, &vscode_roots);
    vscode.retain(|record| {
        if record
            .deduplication_id
            .as_ref()
            .is_some_and(|id| identities.contains(id))
        {
            return false;
        }
        if record
            .session_id
            .as_ref()
            .is_some_and(|session| instants.contains(&(session.clone(), record.timestamp)))
        {
            return false;
        }
        true
    });
    accumulated.extend(vscode);
    accumulated.sort_by(ordered);
    Read {
        records: accumulated,
        notes: Vec::new(),
        reads_own_log: false,
    }
}

fn totals(records: &[AgentUsageRecord]) -> BTreeMap<String, i64> {
    let mut totals: BTreeMap<String, i64> = BTreeMap::new();
    for record in records {
        let Some(session) = record.session_id.as_ref() else {
            continue;
        };
        let mut total = totals.get(session).copied().unwrap_or_default();
        for value in [
            record.tally.input,
            record.tally.cache_write,
            record.tally.cache_read,
            record.tally.output,
            record.unclassified_tokens,
        ] {
            total = total.checked_add(value.max(0)).unwrap_or(i64::MAX);
        }
        totals.insert(session.clone(), total);
    }
    totals
}

fn ordered(lhs: &AgentUsageRecord, rhs: &AgentUsageRecord) -> Ordering {
    lhs.timestamp.cmp(&rhs.timestamp).then_with(|| {
        lhs.deduplication_id
            .as_deref()
            .unwrap_or("")
            .cmp(rhs.deduplication_id.as_deref().unwrap_or(""))
    })
}

pub(super) fn value_text(value: Option<&Value>) -> Option<String> {
    value.and_then(support::text).map(str::to_owned)
}

pub(super) fn field_text(value: &Value, key: &str) -> Option<String> {
    value_text(value.get(key))
}

pub(super) fn value_count(value: Option<&Value>) -> Option<i64> {
    value.and_then(support::count)
}

/// Copilot's own name for the agent that ran a span, normalized.
pub(super) fn agent_label(raw: Option<&str>) -> Option<String> {
    let label = raw.and_then(support::non_blank)?;
    if label == "github.copilot.default" {
        return Some("GitHub Copilot".into());
    }
    if let Some(rest) = label.strip_prefix("github.copilot.") {
        if rest.is_empty() {
            return Some("GitHub Copilot".into());
        }
        let parts: Vec<String> = rest
            .split('.')
            .filter(|part| !part.is_empty())
            .map(titlecased)
            .collect();
        return Some(parts.join("-"));
    }
    if label.contains(':') {
        let parts: Vec<String> = label.split(':').map(titlecased).collect();
        return Some(parts.join(": "));
    }
    Some(label.to_owned())
}

fn titlecased(part: &str) -> String {
    let mut chars = part.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => {
            let mut text: String = first.to_uppercase().collect();
            text.push_str(chars.as_str());
            text
        }
    }
}

pub(super) fn milliseconds(at: Instant) -> i64 {
    let seconds = at.timestamp() as f64 + f64::from(at.timestamp_subsec_nanos()) / 1e9;
    let value = seconds * 1000.0;
    if !value.is_finite() || value < i64::MIN as f64 || value > i64::MAX as f64 {
        return 0;
    }
    value.round() as i64
}

pub(super) fn stable_hash(text: &str) -> String {
    support::hash(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::offline;

    // CopilotLogReaderTests.supportedClientsAndInputs
    #[test]
    fn supported_clients_and_inputs() {
        let env = offline(PathBuf::from("/Users/test"), Instant::UNIX_EPOCH);
        let vars = Environment::new();
        assert!(read(&env, "nope", &[]).records.is_empty());
        assert!(inputs(&env, "nope", &vars).is_empty());

        let paths: Vec<String> = inputs(&env, "copilot", &vars)
            .iter()
            .map(|path| pulse_platform::path_text(path))
            .collect();
        for expected in [
            "/Users/test/.copilot/otel",
            "/Users/test/.copilot/data.db",
            "/Users/test/.copilot/session-state",
            "/Users/test/Library/Application Support/Code/User/workspaceStorage",
            "/Users/test/.config/Code/User/workspaceStorage",
            "/Users/test/AppData/Roaming/Code/User/workspaceStorage",
        ] {
            assert!(paths.iter().any(|path| path == expected));
        }

        let mut vars = Environment::new();
        vars.insert("APPDATA".into(), "/win/roaming".into());
        let windows = inputs(&env, "copilot", &vars);
        assert!(windows.contains(&PathBuf::from("/win/roaming/Code/User/workspaceStorage")));
    }

    // CopilotLogReaderTests.otel
    #[test]
    fn agent_label_default() {
        assert_eq!(
            agent_label(Some("github.copilot.default")).as_deref(),
            Some("GitHub Copilot")
        );
    }
}

use crate::{Environment, Read, Reader, support};
use pulse_engine::{AgentUsageRecord, Instant, TokenTally};
use pulse_platform::Env;
use rusqlite::{Connection, types::ValueRef};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

pub const READER: Reader = Reader {
    clients: &["hermes"],
    inputs: Some(inputs),
    read,
};

fn inputs(env: &Env, _client: &str, variables: &Environment) -> Vec<PathBuf> {
    let home = env.paths.home();
    let root = match variables.get("HERMES_HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => home.join(".hermes"),
    };

    let mut roots = vec![root.join("state.db")];
    let profiles = root.join("profiles");
    let databases: Vec<PathBuf> = support::subdirectories(env.files.as_ref(), &profiles)
        .into_iter()
        .map(|directory| directory.join("state.db"))
        .collect();
    if databases.is_empty() {
        roots.push(profiles);
    } else {
        roots.extend(databases);
    }

    if let Some(local) = variables
        .get("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
    {
        roots.push(PathBuf::from(local).join("hermes/state.db"));
    }
    roots.push(home.join("AppData/Local/hermes/state.db"));
    roots
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let mut records = Vec::new();
    for file in support::files(env.files.as_ref(), roots, &[], &["state.db"], &[]) {
        records.extend(read_file(env, &file));
    }
    records.sort_by(|lhs, rhs| {
        if lhs.timestamp == rhs.timestamp {
            lhs.deduplication_id
                .as_deref()
                .unwrap_or("")
                .cmp(rhs.deduplication_id.as_deref().unwrap_or(""))
        } else {
            lhs.timestamp.cmp(&rhs.timestamp)
        }
    });
    Read::from(records)
}

fn read_file(env: &Env, file: &Path) -> Vec<AgentUsageRecord> {
    let Some(db) = support::database(env.files.as_ref(), file) else {
        return Vec::new();
    };
    let session_columns = support::columns(&db, "sessions");
    if session_columns.is_empty() {
        return Vec::new();
    }
    let sessions = sessions(&db, &session_columns);
    let mut records = per_model(&db, &sessions);
    let covered: HashSet<String> = records
        .iter()
        .filter_map(|record| record.session_id.clone())
        .collect();
    records.extend(session_totals(&sessions, &covered));
    records
}

struct Session {
    model: Option<String>,
    started_at: Option<Instant>,
    input: i64,
    output: i64,
    cache_read: i64,
    cache_write: i64,
    /// Read only to mark a record partial; it is never added to a tally.
    reasoning: i64,
}

fn select_sql(table: &str, columns: &[&str], present: &HashSet<String>) -> String {
    let list = columns
        .iter()
        .map(|column| {
            if present.contains(*column) {
                *column
            } else {
                "NULL"
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("SELECT {list} FROM {table}")
}

fn text_column(row: &rusqlite::Row<'_>, index: usize) -> Option<String> {
    match row.get_ref(index).ok()? {
        ValueRef::Null => None,
        ValueRef::Text(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => Some(value.to_string()),
        ValueRef::Blob(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
    }
}

fn int_column(row: &rusqlite::Row<'_>, index: usize) -> Option<i64> {
    match row.get_ref(index).ok()? {
        ValueRef::Null | ValueRef::Blob(_) => None,
        ValueRef::Integer(value) => (value >= 0).then_some(value),
        ValueRef::Real(value) => {
            if !value.is_finite() || value < 0. {
                return None;
            }
            let truncated = value.trunc();
            (truncated < i64::MAX as f64).then_some(truncated as i64)
        }
        ValueRef::Text(bytes) => {
            let text = String::from_utf8_lossy(bytes);
            text.trim().parse::<i64>().ok().filter(|value| *value >= 0)
        }
    }
}

fn number_column(row: &rusqlite::Row<'_>, index: usize) -> Option<f64> {
    match row.get_ref(index).ok()? {
        ValueRef::Null | ValueRef::Blob(_) => None,
        ValueRef::Integer(value) => Some(value as f64),
        ValueRef::Real(value) => value.is_finite().then_some(value),
        ValueRef::Text(bytes) => {
            let text = String::from_utf8_lossy(bytes);
            text.trim()
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
        }
    }
}

fn sessions(db: &Connection, columns: &HashSet<String>) -> BTreeMap<String, Session> {
    let sql = select_sql(
        "sessions",
        &[
            "id",
            "model",
            "started_at",
            "input_tokens",
            "output_tokens",
            "cache_read_tokens",
            "cache_write_tokens",
            "reasoning_tokens",
        ],
        columns,
    );
    let mut rows_out = BTreeMap::new();
    let Ok(mut statement) = db.prepare(&sql) else {
        return rows_out;
    };
    let Ok(mut rows) = statement.query([]) else {
        return rows_out;
    };
    while let Ok(Some(row)) = rows.next() {
        let Some(id) = text_column(row, 0) else {
            continue;
        };
        let model = text_column(row, 1);
        let started_at = number_column(row, 2).and_then(support::epoch);
        rows_out.insert(
            id,
            Session {
                model,
                started_at,
                input: int_column(row, 3).unwrap_or_default(),
                output: int_column(row, 4).unwrap_or_default(),
                cache_read: int_column(row, 5).unwrap_or_default(),
                cache_write: int_column(row, 6).unwrap_or_default(),
                reasoning: int_column(row, 7).unwrap_or_default(),
            },
        );
    }
    rows_out
}

#[derive(Default)]
struct Sums {
    input: i64,
    cache_write: i64,
    cache_read: i64,
    output: i64,
    reasoning: i64,
}

impl Sums {
    fn total(&self) -> i64 {
        self.input
            .saturating_add(self.cache_write)
            .saturating_add(self.cache_read)
            .saturating_add(self.output)
            .saturating_add(self.reasoning)
    }
}

fn per_model(db: &Connection, sessions: &BTreeMap<String, Session>) -> Vec<AgentUsageRecord> {
    let columns = support::columns(db, "session_model_usage");
    if columns.is_empty() {
        return Vec::new();
    }
    let sql = select_sql(
        "session_model_usage",
        &[
            "session_id",
            "model",
            "billing_provider",
            "input_tokens",
            "output_tokens",
            "cache_read_tokens",
            "cache_write_tokens",
            "reasoning_tokens",
        ],
        &columns,
    );
    let mut groups: BTreeMap<(String, String, Option<String>), Sums> = BTreeMap::new();
    if let Ok(mut statement) = db.prepare(&sql) {
        if let Ok(mut rows) = statement.query([]) {
            while let Ok(Some(row)) = rows.next() {
                let Some(session) = text_column(row, 0) else {
                    continue;
                };
                let Some(model) = text_column(row, 1)
                    .and_then(|value| support::non_blank(&value).map(str::to_owned))
                else {
                    continue;
                };
                let provider = text_column(row, 2);
                let sums = groups.entry((session, model, provider)).or_default();
                sums.input = sums
                    .input
                    .saturating_add(int_column(row, 3).unwrap_or_default());
                sums.output = sums
                    .output
                    .saturating_add(int_column(row, 4).unwrap_or_default());
                sums.cache_read = sums
                    .cache_read
                    .saturating_add(int_column(row, 5).unwrap_or_default());
                sums.cache_write = sums
                    .cache_write
                    .saturating_add(int_column(row, 6).unwrap_or_default());
                sums.reasoning = sums
                    .reasoning
                    .saturating_add(int_column(row, 7).unwrap_or_default());
            }
        }
    }

    let mut records = Vec::new();
    for ((session, model, provider), sums) in groups {
        if sums.total() <= 0 {
            continue;
        }
        let Some(started) = sessions.get(&session).and_then(|stored| stored.started_at) else {
            continue;
        };
        let provider_label = provider.as_deref().unwrap_or("<null>");
        let deduplication_id = format!("hermes:{session}:{model}:{provider_label}");
        if let Some(record) = make_record(
            started,
            model,
            sums.input,
            sums.output,
            sums.reasoning,
            sums.cache_read,
            sums.cache_write,
            session,
            deduplication_id,
        ) {
            records.push(record);
        }
    }
    records
}

fn session_totals(
    sessions: &BTreeMap<String, Session>,
    covered: &HashSet<String>,
) -> Vec<AgentUsageRecord> {
    let mut records = Vec::new();
    for (id, session) in sessions {
        if covered.contains(id) {
            continue;
        }
        let Some(started) = session.started_at else {
            continue;
        };
        let Some(model) = session
            .model
            .as_deref()
            .and_then(support::non_blank)
            .map(str::to_owned)
        else {
            continue;
        };
        if let Some(record) = make_record(
            started,
            model,
            session.input,
            session.output,
            session.reasoning,
            session.cache_read,
            session.cache_write,
            id.clone(),
            id.clone(),
        ) {
            records.push(record);
        }
    }
    records
}

#[allow(clippy::too_many_arguments)]
fn make_record(
    at: Instant,
    model: String,
    input: i64,
    output: i64,
    reasoning: i64,
    cache_read: i64,
    cache_write: i64,
    session_id: String,
    deduplication_id: String,
) -> Option<AgentUsageRecord> {
    let has_cache = cache_read > 0 || cache_write > 0;
    let tally = if has_cache {
        TokenTally {
            output,
            ..Default::default()
        }
    } else {
        TokenTally {
            input,
            output,
            ..Default::default()
        }
    };
    let unclassified = if has_cache { input } else { 0 };
    if tally.total().saturating_add(unclassified) <= 0 {
        return None;
    }
    let is_partial = has_cache || reasoning > 0;
    Some(AgentUsageRecord {
        timestamp: at,
        model,
        tally,
        session_id: Some(session_id),
        session_name: None,
        title: None,
        project: None,
        deduplication_id: Some(deduplication_id),
        provider: None,
        unclassified_tokens: unclassified,
        is_aggregate: true,
        is_partial,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // DatabaseLogReadersTests.catalog: default roots and override.
    #[test]
    fn inputs_name_default_and_override_roots() {
        let env = pulse_platform::replay::offline("/Users/test".into(), Instant::UNIX_EPOCH);
        assert_eq!(
            inputs(&env, "hermes", &Environment::new()),
            [
                PathBuf::from("/Users/test/.hermes/state.db"),
                PathBuf::from("/Users/test/.hermes/profiles"),
                PathBuf::from("/Users/test/AppData/Local/hermes/state.db"),
            ]
        );
        let variables = Environment::from([
            ("HERMES_HOME".to_owned(), "/tmp/hermes".to_owned()),
            ("LOCALAPPDATA".to_owned(), "/tmp/local".to_owned()),
        ]);
        assert_eq!(
            inputs(&env, "hermes", &variables),
            [
                PathBuf::from("/tmp/hermes/state.db"),
                PathBuf::from("/tmp/hermes/profiles"),
                PathBuf::from("/tmp/local/hermes/state.db"),
                PathBuf::from("/Users/test/AppData/Local/hermes/state.db"),
            ]
        );
    }
}

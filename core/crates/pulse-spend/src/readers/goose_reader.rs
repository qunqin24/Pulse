use crate::{AgentUsageRecord, Environment, Read, Reader, TokenTally, support::*};
use chrono::{NaiveDate, NaiveDateTime};
use pulse_engine::Instant;
use pulse_platform::{Env, Files};
use rusqlite::{Row, types::ValueRef};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const READER: Reader = Reader {
    clients: &["goose"],
    inputs: Some(inputs),
    read,
};

/// Every candidate, in priority order, so the fingerprint watches each
/// while the reader takes the first that exists.
fn inputs(env: &Env, _client: &str, vars: &Environment) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let home = env.paths.home();
    if let Some(root) = environment(vars, "GOOSE_PATH_ROOT") {
        candidates.push(PathBuf::from(root).join("data/sessions/sessions.db"));
    }
    candidates.push(home.join("Library/Application Support/goose/sessions/sessions.db"));
    candidates.push(xdg_data_home(home, vars).join("goose/sessions/sessions.db"));
    candidates.push(home.join("Library/Application Support/Block/goose/sessions/sessions.db"));
    candidates.push(home.join(".local/share/Block/goose/sessions/sessions.db"));
    if let Some(roaming) = env.paths.roaming_data() {
        candidates.push(roaming.join("Block/goose/data/sessions/sessions.db"));
    }
    candidates
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let candidates: Vec<&PathBuf> = roots
        .iter()
        .filter(|root| root.file_name().and_then(|s| s.to_str()) == Some("sessions.db"))
        .collect();
    let Some(database) = candidates.into_iter().find(|path| env.files.exists(path)) else {
        return Read::default();
    };
    Read::from(read_database(env.files.as_ref(), database))
}

fn environment<'a>(vars: &'a Environment, key: &str) -> Option<&'a str> {
    vars.get(key)
        .map(String::as_str)
        .filter(|value| !value.is_empty())
}

fn xdg_data_home(home: &Path, vars: &Environment) -> PathBuf {
    environment(vars, "XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"))
}

fn read_database(fs: &dyn Files, file: &Path) -> Vec<AgentUsageRecord> {
    let Some(database) = database(fs, file) else {
        return Vec::new();
    };
    let present = columns(&database, "sessions");
    if present.is_empty() {
        return Vec::new();
    }

    let declared = [
        "id",
        "model_config_json",
        "created_at",
        "input_tokens",
        "output_tokens",
        "total_tokens",
        "accumulated_input_tokens",
        "accumulated_output_tokens",
        "accumulated_total_tokens",
    ];
    let list = declared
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
    let sql = format!("SELECT {list} FROM sessions");
    let Ok(mut statement) = database.prepare(&sql) else {
        return Vec::new();
    };
    let Ok(mut rows) = statement.query([]) else {
        return Vec::new();
    };
    let mut records = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        if let Some(record) = read_row(row) {
            records.push(record);
        }
    }
    records
}

fn read_row(row: &Row<'_>) -> Option<AgentUsageRecord> {
    let id = sqlite_text(row, 0)?;
    let config = sqlite_text(row, 1)?;
    let model = model(&config)?;
    let created_at = sqlite_text(row, 2)?;
    let timestamp = goose_utc(&created_at)?;

    let input = int_column(row, 6)
        .or_else(|| int_column(row, 3))
        .unwrap_or(0);
    let output = int_column(row, 7)
        .or_else(|| int_column(row, 4))
        .unwrap_or(0);
    let total = int_column(row, 8)
        .or_else(|| int_column(row, 5))
        .unwrap_or(0);
    if input <= 0 && output <= 0 && total <= 0 {
        return None;
    }

    let known = input + output;
    Some(AgentUsageRecord {
        timestamp,
        model,
        tally: TokenTally {
            input,
            output,
            ..Default::default()
        },
        session_id: Some(id.clone()),
        deduplication_id: Some(id),
        unclassified_tokens: (total - known).max(0),
        is_aggregate: true,
        ..Default::default()
    })
}

/// `model_config_json.model_name`, or nil when the config is not an object
/// or the name is blank.
fn model(config: &str) -> Option<String> {
    let value: Value = serde_json::from_str(config).ok()?;
    let object = value.as_object()?;
    object.get("model_name").and_then(text).map(str::to_owned)
}

fn sqlite_text(row: &Row<'_>, column: usize) -> Option<String> {
    match row.get_ref(column).ok()? {
        ValueRef::Null => None,
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => Some(format!("{value}")),
        ValueRef::Text(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(bytes) => {
            let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
            Some(String::from_utf8_lossy(bytes.get(..end)?).into_owned())
        }
    }
}

fn int_column(row: &Row<'_>, column: usize) -> Option<i64> {
    let value = match row.get_ref(column).ok()? {
        ValueRef::Null => return None,
        ValueRef::Integer(value) => value,
        ValueRef::Real(value) => value as i64,
        ValueRef::Text(bytes) => std::str::from_utf8(bytes).ok()?.trim().parse().ok()?,
        ValueRef::Blob(_) => return None,
    };
    (value >= 0).then_some(value)
}

fn goose_utc(text: &str) -> Option<Instant> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(date) = iso(trimmed) {
        return Some(date);
    }
    if let Ok(date) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
        return Some(date.and_utc());
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Some(date.and_hms_opt(0, 0, 0)?.and_utc());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::offline;

    #[test]
    fn inputs_cover_all_data_roots() {
        let env = offline("/home/user".into(), Instant::UNIX_EPOCH);
        let roots = inputs(&env, "goose", &Environment::new());
        assert_eq!(
            roots,
            [
                PathBuf::from("/home/user/Library/Application Support/goose/sessions/sessions.db"),
                PathBuf::from("/home/user/.local/share/goose/sessions/sessions.db"),
                PathBuf::from(
                    "/home/user/Library/Application Support/Block/goose/sessions/sessions.db"
                ),
                PathBuf::from("/home/user/.local/share/Block/goose/sessions/sessions.db"),
            ]
        );
    }
}

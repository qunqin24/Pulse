use crate::{AgentUsageRecord, Environment, Read, TokenTally, support};
use pulse_platform::Env;
use rusqlite::types::ValueRef;
use serde_json::{Map, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

pub const READER: crate::Reader = crate::Reader {
    clients: &["micode"],
    inputs: Some(inputs),
    read: records,
};

fn inputs(env: &Env, _client: &str, vars: &Environment) -> Vec<PathBuf> {
    let home = env.paths.home();
    vec![
        crate::paths::xdg_data_home(home, vars).join("mimocode"),
        crate::paths::application_support(home).join("orca/mimocode-hooks/shared/data"),
    ]
}

fn records(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let mut files = support::files(env.files.as_ref(), roots, &["db"], &[], &[]);
    files.retain(|file| {
        file.file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|name| name.starts_with("mimocode") && name.ends_with(".db"))
    });
    let mut records = Vec::new();
    for file in files {
        records.extend(read(env, &file));
    }
    records.into()
}

fn read(env: &Env, file: &Path) -> Vec<AgentUsageRecord> {
    let Some(db) = support::database(env.files.as_ref(), file) else {
        return Vec::new();
    };
    if support::columns(&db, "message").is_empty() {
        return Vec::new();
    }
    let directories = directories(&db);
    let mut records = Vec::new();
    let Ok(mut statement) = db.prepare("SELECT id, session_id, data FROM message") else {
        return records;
    };
    let Ok(mut rows) = statement.query([]) else {
        return records;
    };
    while let Ok(Some(row)) = rows.next() {
        let Some(row_id) = column_text(row, 0) else {
            continue;
        };
        let Some(session_column) = column_text(row, 1) else {
            continue;
        };
        let Some(data) = column_text(row, 2) else {
            continue;
        };
        let Ok(payload) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        let Some(payload) = payload.as_object() else {
            continue;
        };
        if payload.get("role").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let Some(model) = payload.get("modelID").and_then(support::text) else {
            continue;
        };
        let Some(time) = payload.get("time").filter(|v| v.is_object()) else {
            continue;
        };
        let Some(created) = time.get("created").and_then(support::number) else {
            continue;
        };
        let Some(timestamp) = support::epoch(created) else {
            continue;
        };
        let counts = payload
            .get("tokens")
            .filter(|v| v.is_object())
            .and_then(Value::as_object);
        let Some(tally) = opencode_tally(counts) else {
            continue;
        };

        let session = payload
            .get("sessionID")
            .and_then(support::text)
            .or_else(|| payload.get("session_id").and_then(support::text))
            .map(str::to_owned)
            .unwrap_or_else(|| session_column.clone());
        let directory = directories.get(&session_column);
        let workspace = payload
            .get("path")
            .filter(|v| v.is_object())
            .and_then(|path| path.get("root"))
            .and_then(support::text)
            .map(str::to_owned)
            .or_else(|| directory.cloned());
        let embedded = payload.get("id").and_then(support::text).map(str::to_owned);
        let deduplication_id =
            embedded.unwrap_or_else(|| format!("micode:{}:{row_id}", pulse_platform::path_text(file)));
        records.push(AgentUsageRecord {
            timestamp,
            model: model.to_owned(),
            tally,
            session_id: Some(session),
            session_name: None,
            title: None,
            project: workspace,
            deduplication_id: Some(deduplication_id),
            provider: None,
            unclassified_tokens: 0,
            is_aggregate: false,
            is_partial: false,
        });
    }
    records
}

fn directories(db: &rusqlite::Connection) -> HashMap<String, String> {
    let columns = support::columns(db, "session");
    if columns.is_empty() || !columns.contains("directory") {
        return HashMap::new();
    }
    let mut directories = HashMap::new();
    let Ok(mut statement) = db.prepare("SELECT id, directory FROM session") else {
        return directories;
    };
    let Ok(mut rows) = statement.query([]) else {
        return directories;
    };
    while let Ok(Some(row)) = rows.next() {
        let Some(id) = column_text(row, 0) else {
            continue;
        };
        let Some(directory) = column_text(row, 1) else {
            continue;
        };
        directories.insert(id, directory);
    }
    directories
}

/// OpenCode's output-with-reasoning rule as MiMo Code's store writes it.
fn opencode_tally(counts: Option<&Map<String, Value>>) -> Option<TokenTally> {
    let cache = counts
        .and_then(|object| object.get("cache"))
        .filter(|v| v.is_object())
        .and_then(Value::as_object);
    let value = |key: &str| counts.and_then(|object| object.get(key));
    let cache_value = |key: &str| cache.and_then(|object| object.get(key));
    let count_or_zero = |value: Option<&Value>| match value {
        None => Some(0),
        Some(value) if value.is_null() => Some(0),
        Some(value) => support::count(value),
    };

    let input = count_or_zero(value("input"))?;
    let cache_write = count_or_zero(cache_value("write"))?;
    let cache_read = count_or_zero(cache_value("read"))?;
    let output = count_or_zero(value("output"))?;
    let reasoning = count_or_zero(value("reasoning"))?;
    let total = count_or_zero(value("total"))?;
    let mut tally = TokenTally {
        input,
        cache_write,
        cache_read,
        output,
        ..Default::default()
    };
    let base = tally.checked_total()?;
    let stated = matches!(value("total"), Some(value) if !value.is_null());
    let folded = output >= reasoning && stated && total > 0 && total == base;
    if !folded {
        if reasoning > i64::MAX - base {
            return None;
        }
        tally.output = tally.output.checked_add(reasoning)?;
    }
    (base > 0 || tally.output > 0).then_some(tally)
}

fn column_text(row: &rusqlite::Row<'_>, index: usize) -> Option<String> {
    match row.get_ref(index).ok()? {
        ValueRef::Null => None,
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => Some(format_swift_double(value)),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            std::str::from_utf8(bytes).ok().map(str::to_owned)
        }
    }
}

fn format_swift_double(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let text = value.to_string();
    if value.fract() == 0.0 && !text.contains(['.', 'e', 'E']) {
        format!("{text}.0")
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_engine::Instant;
    use std::collections::BTreeMap;

    // DatabaseLogReadersTests.micodeUnionAndDedup
    #[test]
    fn inputs_paths() {
        let env = pulse_platform::replay::offline("/Users/test".into(), Instant::UNIX_EPOCH);
        assert_eq!(
            inputs(&env, "micode", &BTreeMap::new()),
            [
                PathBuf::from("/Users/test/.local/share/mimocode"),
                PathBuf::from(
                    "/Users/test/Library/Application Support/orca/mimocode-hooks/shared/data"
                ),
            ]
        );
        let mut vars = BTreeMap::new();
        vars.insert("XDG_DATA_HOME".to_owned(), "/opt/xdg".to_owned());
        assert_eq!(
            inputs(&env, "micode", &vars).first(),
            Some(&PathBuf::from("/opt/xdg/mimocode"))
        );
    }
}

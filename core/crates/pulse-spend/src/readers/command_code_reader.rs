use crate::{AgentUsageRecord, Environment, Read, Reader, TokenTally, support::*};
use pulse_engine::Instant;
use pulse_platform::{Env, Files};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

pub const READER: Reader = Reader {
    clients: &["commandcode"],
    inputs: Some(inputs),
    read: read,
};

fn inputs(env: &Env, _client: &str, _vars: &Environment) -> Vec<PathBuf> {
    vec![
        env.paths.home().join(".commandcode/projects"),
        env.paths.home().join(".commandcode/config.json"),
    ]
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let config_model = config_model(env.files.as_ref(), roots);
    let mut files = files(
        env.files.as_ref(),
        roots,
        &["jsonl"],
        &[],
        &[],
    )
    .into_iter()
    .filter(|path| {
        !path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|name| name.ends_with(".checkpoints.jsonl"))
    })
    .collect::<Vec<_>>();
    files.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    let mut records = Vec::new();
    for file in files {
        records.extend(parse(
            env.files.as_ref(),
            &file,
            config_model.as_deref(),
        ));
    }
    Read::from(records)
}

struct Entry {
    index: usize,
    id: Option<String>,
    parent: Option<String>,
    r#type: Option<String>,
    model: Option<String>,
    role: Option<String>,
    timestamp: Option<Instant>,
    session: Option<String>,
    tally: Option<TokenTally>,
}

fn field(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(text).map(str::to_owned)
}

fn parse(fs: &dyn Files, file: &Path, config_model: Option<&str>) -> Vec<AgentUsageRecord> {
    let Some(data) = fs.read(file) else {
        return Vec::new();
    };
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned();
    let mut header_session: Option<String> = None;
    let mut entries: Vec<Entry> = Vec::new();

    for (index, row) in json_lines(&data).enumerate() {
        let kind = field(&row, "type");
        if kind.as_deref() == Some("session") {
            if let Some(id) = field(&row, "id") {
                header_session = Some(id);
            }
            continue;
        }
        let message = row.get("message").filter(|v| v.is_object());
        let role = message
            .and_then(|m| field(m, "role"))
            .or_else(|| field(&row, "role"));
        let tally = row.get("usage").filter(|v| v.is_object()).map(|usage| {
            let n = |key: &str| usage.get(key).and_then(count).unwrap_or_default();
            TokenTally {
                input: n("inputTokens"),
                cache_write: n("cacheWriteTokens"),
                cache_read: n("cacheReadTokens"),
                output: n("outputTokens"),
                ..Default::default()
            }
        });
        let timestamp = if role.as_deref() == Some("assistant") {
            row.get("timestamp").and_then(|v| timestamp(v, false))
        } else {
            None
        };
        let model = field(&row, "model")
            .and_then(|raw| model_id(&raw).map(str::to_owned));
        entries.push(Entry {
            index,
            id: field(&row, "id"),
            parent: field(&row, "parentId"),
            r#type: kind,
            model,
            role,
            timestamp,
            session: field(&row, "sessionId"),
            tally,
        });
    }

    let has_tree = entries.iter().any(|entry| entry.parent.is_some());
    let mut by_id: HashMap<String, usize> = HashMap::new();
    for (position, entry) in entries.iter().enumerate() {
        if let Some(id) = &entry.id {
            by_id.insert(id.clone(), position);
        }
    }
    let mut inherited_models: HashMap<String, String> = HashMap::new();
    let mut records = Vec::new();
    let mut current_model: Option<String> = None;

    for entry in &entries {
        if entry.r#type.as_deref() == Some("model_change") {
            if let Some(model) = &entry.model {
                current_model = Some(model.clone());
            }
            continue;
        }
        let (Some(timestamp), Some(tally)) = (entry.timestamp, entry.tally.clone()) else {
            continue;
        };
        if entry.role.as_deref() != Some("assistant") || tally.total() <= 0 {
            continue;
        }

        let inherited = if entry.model.is_some() {
            None
        } else if has_tree {
            ancestor_model(entry, &entries, &by_id, &mut inherited_models)
        } else {
            current_model.clone()
        };
        let model = entry
            .model
            .clone()
            .or(inherited)
            .or_else(|| config_model.map(str::to_owned));
        let Some(model) = model else {
            continue;
        };

        let session = header_session
            .clone()
            .or_else(|| entry.session.clone())
            .unwrap_or_else(|| stem.clone());
        let identity = match &entry.id {
            Some(id) => format!("commandcode:{session}:{id}"),
            None => format!(
                "commandcode:{session}:line{}:{}",
                entry.index,
                swift_double(timestamp_seconds(timestamp))
            ),
        };
        records.push(AgentUsageRecord {
            timestamp,
            model,
            tally,
            session_id: Some(session),
            deduplication_id: Some(identity),
            ..Default::default()
        });
    }
    records
}

/// The nearest stated model on this reply's own ancestry, not the last
/// model change in file order. Memoized so long branches stay linear;
/// missing parents and cycles stop without borrowing a sibling's model.
fn ancestor_model(
    entry: &Entry,
    entries: &[Entry],
    by_id: &HashMap<String, usize>,
    cache: &mut HashMap<String, String>,
) -> Option<String> {
    let mut visited: HashSet<String> = HashSet::new();
    let mut cursor = entry.parent.clone();
    let mut model: Option<String> = None;
    while let Some(id) = cursor {
        if !visited.insert(id.clone()) {
            break;
        }
        if let Some(cached) = cache.get(&id) {
            model = Some(cached.clone());
            break;
        }
        let Some(position) = by_id.get(&id).copied() else {
            break;
        };
        let Some(ancestor) = entries.get(position) else {
            break;
        };
        if let Some(stated) = &ancestor.model {
            model = Some(stated.clone());
            break;
        }
        cursor = ancestor.parent.clone();
    }
    if let Some(model) = &model {
        for id in &visited {
            cache.insert(id.clone(), model.clone());
        }
    }
    model
}

fn config_model(fs: &dyn Files, roots: &[PathBuf]) -> Option<String> {
    for root in roots {
        if root.file_name().and_then(|s| s.to_str()) != Some("config.json") {
            continue;
        }
        let Some(object) = json(fs, root).filter(|v| v.is_object()) else {
            continue;
        };
        if let Some(model) = object
            .get("model")
            .and_then(text)
            .and_then(model_id)
            .map(str::to_owned)
        {
            return Some(model);
        }
    }
    None
}

fn timestamp_seconds(at: Instant) -> f64 {
    at.timestamp() as f64 + f64::from(at.timestamp_subsec_nanos()) / 1e9
}

/// Swift's `String(describing: Double)` keeps a `.0` on whole values.
fn swift_double(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{value:.1}")
    } else {
        format!("{value}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::offline;

    #[test]
    fn inputs_name_projects_and_config() {
        let env = offline("/Users/nobody".into(), Instant::UNIX_EPOCH);
        let roots = inputs(&env, "commandcode", &Environment::new());
        assert_eq!(
            roots,
            [
                PathBuf::from("/Users/nobody/.commandcode/projects"),
                PathBuf::from("/Users/nobody/.commandcode/config.json"),
            ]
        );
    }
}

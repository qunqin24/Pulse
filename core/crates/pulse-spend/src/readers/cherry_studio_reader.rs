use crate::{Environment, Read, Reader, support};
use pulse_engine::{AgentUsageRecord, Instant, TokenTally};
use pulse_platform::Env;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

pub const READER: Reader = Reader {
    clients: &["cherrystudio"],
    inputs: Some(inputs),
    read,
};

fn inputs(env: &Env, _client: &str, _variables: &Environment) -> Vec<PathBuf> {
    let home = env.paths.home();
    let application_support = "Library/Application Support/CherryStudio";
    let config = ".config/CherryStudio";
    // V2 is listed before V1 everywhere so a same-named session in both
    // trees resolves to the current one.
    let mut trees = vec![home.join(application_support), home.join(config)];
    if let Some(roaming) = env.paths.roaming_data() {
        trees.push(roaming.join("CherryStudio"));
    }
    trees
        .iter()
        .flat_map(|tree| {
            [
                tree.join("Data/Agents/.claude/projects"),
                tree.join(".claude/projects"),
            ]
        })
        .collect()
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let mut seen_relative = HashSet::new();
    let mut records = Vec::new();
    for root in roots {
        for file in support::files(
            env.files.as_ref(),
            std::slice::from_ref(root),
            &["jsonl"],
            &[],
            &[],
        ) {
            let relative = relative_path(&file, root);
            if !seen_relative.insert(relative.clone()) {
                continue;
            }
            parse(env, &file, &relative, &mut records);
        }
    }
    Read::from(records)
}

fn relative_path(file: &Path, root: &Path) -> String {
    file.strip_prefix(root)
        .ok()
        .filter(|path| !path.as_os_str().is_empty())
        .map_or_else(
            || {
                file.file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
            },
            pulse_platform::path_text,
        )
}

#[derive(Default)]
struct Snapshot {
    input: i64,
    cache_write: i64,
    cache_read: i64,
    output: i64,
    timestamp: Option<Instant>,
    model: Option<String>,
}

fn parse(env: &Env, file: &Path, relative: &str, out: &mut Vec<AgentUsageRecord>) {
    let Some(data) = env.files.read(file) else {
        return;
    };
    let session = file
        .file_stem()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let project = file
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .and_then(support::non_blank)
        .map(str::to_owned);

    let mut identified: BTreeMap<String, Snapshot> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut unidentified: Vec<AgentUsageRecord> = Vec::new();

    for row in support::json_lines(&data) {
        if row.get("type").and_then(support::text) != Some("assistant") {
            continue;
        }
        let Some(message) = row.get("message").filter(|value| value.is_object()) else {
            continue;
        };
        let Some(usage) = message.get("usage").filter(|value| value.is_object()) else {
            continue;
        };

        let count = |key: &str| usage.get(key).and_then(support::count).unwrap_or_default();
        let input = count("input_tokens");
        let cache_read = count("cache_read_input_tokens");
        let cache_write = count("cache_creation_input_tokens");
        let output = count("output_tokens");
        let total = input
            .saturating_add(cache_read)
            .saturating_add(cache_write)
            .saturating_add(output);
        if total <= 0 {
            continue;
        }

        let timestamp = row
            .get("timestamp")
            .and_then(|value| support::timestamp(value, false))
            .or_else(|| {
                message
                    .get("timestamp")
                    .and_then(|value| support::timestamp(value, false))
            });

        let text = |value: Option<&Value>| value.and_then(support::text).map(str::to_owned);
        let identity = text(row.get("requestId"))
            .or_else(|| text(message.get("requestId")))
            .or_else(|| text(message.get("id")))
            .or_else(|| text(row.get("uuid")));

        let Some(model) = text(message.get("model")) else {
            continue;
        };

        let tally = TokenTally {
            input,
            cache_write,
            cache_read,
            output,
            ..Default::default()
        };

        let Some(identity) = identity else {
            let Some(timestamp) = timestamp else {
                continue;
            };
            unidentified.push(record(
                timestamp,
                model,
                tally,
                session.clone(),
                project.clone(),
                None,
            ));
            continue;
        };

        let is_new = !identified.contains_key(&identity);
        if is_new {
            order.push(identity.clone());
        }
        let snapshot = identified.entry(identity).or_default();
        snapshot.input = snapshot.input.max(input);
        snapshot.cache_write = snapshot.cache_write.max(cache_write);
        snapshot.cache_read = snapshot.cache_read.max(cache_read);
        snapshot.output = snapshot.output.max(output);
        if snapshot.model.is_none() {
            snapshot.model = Some(model);
        }
        if let Some(at) = timestamp {
            if snapshot.timestamp.is_none_or(|old| at > old) {
                snapshot.timestamp = Some(at);
            }
        }
    }

    let mut records = unidentified;
    for identity in order {
        let Some(snapshot) = identified.remove(&identity) else {
            continue;
        };
        let (Some(timestamp), Some(model)) = (snapshot.timestamp, snapshot.model) else {
            continue;
        };
        records.push(record(
            timestamp,
            model,
            TokenTally {
                input: snapshot.input,
                cache_write: snapshot.cache_write,
                cache_read: snapshot.cache_read,
                output: snapshot.output,
                ..Default::default()
            },
            session.clone(),
            project.clone(),
            Some(format!("cherrystudio:{relative}:{identity}")),
        ));
    }
    out.extend(records);
}

fn record(
    timestamp: Instant,
    model: String,
    tally: TokenTally,
    session_id: String,
    project: Option<String>,
    deduplication_id: Option<String>,
) -> AgentUsageRecord {
    AgentUsageRecord {
        timestamp,
        model,
        tally,
        session_id: Some(session_id),
        session_name: None,
        title: None,
        project,
        deduplication_id,
        provider: None,
        unclassified_tokens: 0,
        is_aggregate: false,
        is_partial: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // EditorLogReadersTests.standaloneInputs
    #[test]
    fn inputs_match_editor_paths() {
        let env = pulse_platform::replay::offline("/Users/test".into(), Instant::UNIX_EPOCH);
        let roots: Vec<String> = inputs(&env, "cherrystudio", &Environment::new())
            .into_iter()
            .map(|path| pulse_platform::path_text(&path))
            .collect();
        assert_eq!(
            roots.first().map(String::as_str),
            Some(
                "/Users/test/Library/Application Support/CherryStudio/Data/Agents/.claude/projects"
            )
        );
        assert!(roots.contains(
            &"/Users/test/Library/Application Support/CherryStudio/.claude/projects".to_owned()
        ));
        assert!(
            roots.contains(
                &"/Users/test/.config/CherryStudio/Data/Agents/.claude/projects".to_owned()
            )
        );
        assert!(roots.contains(&"/Users/test/.config/CherryStudio/.claude/projects".to_owned()));
    }
}

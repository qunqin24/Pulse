use crate::{AgentUsageRecord, Read, TokenTally, support};
use pulse_platform::Env;
use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
};

pub const READER: crate::Reader = crate::Reader {
    clients: &["prime-agent"],
    inputs: None,
    read: records,
};

fn records(env: &Env, _client: &str, roots: &[PathBuf]) -> Read {
    let files: Vec<_> = support::files(env.files.as_ref(), roots, &["jsonl"], &[], &[])
        .into_iter()
        .map(|path| crate::pi::parse(env.files.as_ref(), &path))
        .collect();

    let mut parent_of: HashMap<String, String> = HashMap::new();
    for file in &files {
        if let Some(parent) = &file.parent_session {
            parent_of.insert(path_string(&file.path), standardize(parent));
        }
    }

    let child_totals: Vec<(String, TokenTally)> = files
        .iter()
        .filter(|file| file.rlm_depth.unwrap_or(0) > 0)
        .map(|file| {
            let tally = file
                .messages
                .iter()
                .fold(TokenTally::default(), |sum, message| {
                    sum + message.tally.clone()
                });
            (path_string(&file.path), tally)
        })
        .collect();

    let mut consumed_children: HashSet<String> = HashSet::new();
    let mut seen_attributions: HashSet<String> = HashSet::new();
    let mut reductions: HashMap<String, TokenTally> = HashMap::new();

    for file in &files {
        let file_path = path_string(&file.path);
        for attribution in &file.attributions {
            let Some(id) = &attribution.id else {
                continue;
            };
            let Some(target) = &attribution.target_id else {
                continue;
            };
            let lineage = lineage_root(&file_path, &parent_of);
            let key = format!("{lineage}#{id}");
            if !seen_attributions.insert(key) {
                continue;
            }
            if attribution.aggregate_usage.total() <= 0 || attribution.child_usage.total() <= 0 {
                continue;
            }
            let Some(message) = file.messages.iter().find(|message| {
                message.id.as_deref() == Some(target.as_str())
                    && message.tally == attribution.aggregate_usage
            }) else {
                continue;
            };
            let Some(index) = child_totals.iter().position(|(path, tally)| {
                !consumed_children.contains(path)
                    && *tally == attribution.child_usage
                    && is_descendant(path, &lineage, &parent_of)
            }) else {
                continue;
            };
            if let Some((child, _)) = child_totals.get(index) {
                consumed_children.insert(child.clone());
            }
            let identity = deduplication_id(message);
            let current = reductions.get(&identity).cloned().unwrap_or_default();
            reductions.insert(identity, current + attribution.child_usage.clone());
        }
    }

    let mut records = Vec::new();
    let mut incomplete = false;
    for file in &files {
        let session_id = file.id.clone();
        for message in &file.messages {
            let mut tally = message.tally.clone();
            let identity = deduplication_id(message);
            if let Some(subtract) = reductions.get(&identity) {
                tally = TokenTally {
                    input: tally.input.saturating_sub(subtract.input).max(0),
                    cache_write: tally
                        .cache_write
                        .saturating_sub(subtract.cache_write)
                        .max(0),
                    cache_read: tally.cache_read.saturating_sub(subtract.cache_read).max(0),
                    output: tally.output.saturating_sub(subtract.output).max(0),
                    ..Default::default()
                };
            }
            if tally.total() <= 0 && message.unclassified <= 0 {
                continue;
            }
            let (Some(session), Some(timestamp), Some(model)) = (
                session_id.as_ref(),
                message.timestamp,
                message.model.as_ref(),
            ) else {
                incomplete = true;
                continue;
            };
            records.push(AgentUsageRecord {
                timestamp,
                model: model.clone(),
                tally,
                session_id: Some(session.clone()),
                session_name: None,
                title: None,
                project: file.cwd.clone(),
                deduplication_id: Some(identity),
                provider: None,
                unclassified_tokens: message.unclassified,
                is_aggregate: false,
                is_partial: false,
            });
        }
    }
    if incomplete {
        for record in &mut records {
            record.is_partial = true;
        }
    }
    records.into()
}

fn lineage_root(start: &str, parent_of: &HashMap<String, String>) -> String {
    let mut chain: Vec<String> = Vec::new();
    let mut current = start.to_owned();
    loop {
        if let Some(index) = chain.iter().position(|path| path == &current) {
            return chain
                .get(index..)
                .and_then(|tail| tail.iter().min().cloned())
                .unwrap_or(current);
        }
        chain.push(current.clone());
        match parent_of.get(&current) {
            Some(parent) => current = parent.clone(),
            None => return current,
        }
    }
}

fn is_descendant(child: &str, ancestor: &str, parent_of: &HashMap<String, String>) -> bool {
    let mut current = Some(child.to_owned());
    let mut visited: HashSet<String> = HashSet::new();
    while let Some(path) = current {
        if path == ancestor {
            return true;
        }
        if !visited.insert(path.clone()) {
            return false;
        }
        current = parent_of.get(&path).cloned();
    }
    false
}

fn deduplication_id(message: &crate::pi::Message) -> String {
    if let Some(response_id) = &message.response_id {
        return format!("prime-agent:response:{response_id}");
    }
    let milliseconds = message.timestamp.map(rounded_millis).unwrap_or(0);
    let tally = &message.tally;
    format!(
        "prime-agent:message:{}:{milliseconds}:{}:{}:{}:{}:{}:{}",
        message.id.as_deref().unwrap_or(""),
        message.provider.as_deref().unwrap_or(""),
        message.model.as_deref().unwrap_or(""),
        tally.input,
        tally.output,
        tally.cache_read,
        tally.cache_write
    )
}

fn rounded_millis(at: pulse_model::Instant) -> i64 {
    let seconds = at.timestamp() as f64 + f64::from(at.timestamp_subsec_nanos()) / 1e9;
    (seconds * 1000.0).round() as i64
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn standardize(raw: &str) -> String {
    let mut result = PathBuf::new();
    for component in Path::new(raw).components() {
        match component {
            Component::Prefix(_) => (),
            Component::RootDir => result.push("/"),
            Component::CurDir => (),
            Component::ParentDir => {
                result.pop();
            }
            Component::Normal(part) => result.push(part),
        }
    }
    path_string(&result)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    // SessionLogReadersTests.inputsNameDocumentedRoots
    #[test]
    fn inputs_paths() {
        let env = pulse_platform::replay::offline(
            "/Users/test".into(),
            pulse_engine::Instant::UNIX_EPOCH,
        );
        assert_eq!(
            crate::inputs(&env, "prime-agent", &BTreeMap::new()),
            [
                PathBuf::from("/Users/test/.prime/agent/sessions"),
                PathBuf::from("/Users/test/.prime/agent/session-artifacts"),
            ]
        );
        let mut vars = BTreeMap::new();
        vars.insert(
            "PRIME_AGENT_CODING_AGENT_DIR".to_owned(),
            "/data/prime".to_owned(),
        );
        let roots = crate::inputs(&env, "prime-agent", &vars);
        assert!(roots.contains(&PathBuf::from("/data/prime/sessions")));
        assert!(roots.contains(&PathBuf::from("/data/prime/session-artifacts")));
    }
}

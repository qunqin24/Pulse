//! Roo Code, Kilo Code and Cline's VS Code task logs, matching
//! `VSCodeTaskLogReader`.
use crate::{AgentUsageRecord, Reader, TokenTally, support::*};
use pulse_platform::Env;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub const READER: Reader = Reader {
    clients: &["roocode", "kilocode", "cline"],
    inputs: Some(inputs),
    read,
};

const DESKTOP_EDITORS: &[&str] = &["Code", "Code - Insiders", "VSCodium"];
const REMOTE_SERVERS: &[&str] = &[".vscode-server", ".vscode-server-insiders"];

fn extension_id(client: &str) -> Option<&'static str> {
    match client {
        "roocode" => Some("rooveterinaryinc.roo-cline"),
        "kilocode" => Some("kilocode.kilo-code"),
        "cline" => Some("saoudrizwan.claude-dev"),
        _ => None,
    }
}

fn inputs(env: &Env, client: &str, _environment: &crate::Environment) -> Vec<PathBuf> {
    let Some(extension) = extension_id(client) else {
        return Vec::new();
    };
    let home = env.paths.home();
    let mut roots = Vec::new();
    for editor in DESKTOP_EDITORS {
        roots.push(
            home.join("Library/Application Support")
                .join(editor)
                .join("User/globalStorage")
                .join(extension)
                .join("tasks"),
        );
        roots.push(
            home.join(".config")
                .join(editor)
                .join("User/globalStorage")
                .join(extension)
                .join("tasks"),
        );
        if let Some(roaming) = env.paths.roaming_data() {
            roots.push(
                roaming
                    .join(editor)
                    .join("User/globalStorage")
                    .join(extension)
                    .join("tasks"),
            );
        }
    }
    for server in REMOTE_SERVERS {
        roots.push(
            home.join(server)
                .join("data/User/globalStorage")
                .join(extension)
                .join("tasks"),
        );
    }
    roots
}

#[derive(Default)]
struct Task {
    messages: Option<PathBuf>,
    history: Option<PathBuf>,
}

#[derive(Default)]
struct Details {
    model: Option<String>,
    agent: Option<String>,
}

fn read(env: &Env, _client: &str, roots: &[PathBuf]) -> crate::Read {
    let fs = env.files.as_ref();
    let mut tasks: BTreeMap<PathBuf, Task> = BTreeMap::new();
    for file in files(
        fs,
        roots,
        &[],
        &["ui_messages.json", "api_conversation_history.json"],
        &[],
    ) {
        let Some(directory) = file.parent().map(Path::to_owned) else {
            continue;
        };
        let name = file
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let task = tasks.entry(directory).or_default();
        match name {
            "ui_messages.json" => task.messages = Some(file),
            "api_conversation_history.json" => task.history = Some(file),
            _ => {}
        }
    }
    let mut records = Vec::new();
    for (directory, task) in tasks {
        let Some(messages) = task.messages else {
            continue;
        };
        let session = directory
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_owned();
        let details = task
            .history
            .as_deref()
            .and_then(|path| environment_details(fs, path));
        records.extend(parse_messages(fs, &messages, &session, details.as_ref()));
    }
    crate::Read::from(records)
}

fn environment_details(fs: &dyn pulse_platform::Files, path: &Path) -> Option<Details> {
    let data = fs.read(path)?;
    let text = String::from_utf8(data).ok()?;
    Some(parse_details(&text))
}

fn parse_details(text: &str) -> Details {
    let mut details = Details::default();
    for block in blocks(text) {
        if let Some(model) = last_tag("model", block) {
            details.model = Some(model);
        }
        if let Some(agent) = last_tag("slug", block).or_else(|| last_tag("name", block)) {
            details.agent = Some(agent);
        }
    }
    details
}

fn blocks(text: &str) -> Vec<&str> {
    let open = "<environment_details>";
    let close = "</environment_details>";
    let mut found = Vec::new();
    let mut search = 0usize;
    while let Some(relative) = text.get(search..).and_then(|tail| tail.find(open)) {
        let content_start = match search
            .checked_add(relative)
            .and_then(|n| n.checked_add(open.len()))
        {
            Some(value) => value,
            None => break,
        };
        let Some(close_relative) = text.get(content_start..).and_then(|tail| tail.find(close))
        else {
            break;
        };
        let close_start = content_start.saturating_add(close_relative);
        if let Some(block) = text.get(content_start..close_start) {
            found.push(block);
        }
        search = close_start.saturating_add(close.len());
    }
    found
}

fn last_tag(tag: &str, text: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut value = None;
    let mut search = 0usize;
    while let Some(relative) = text.get(search..).and_then(|tail| tail.find(&open)) {
        let content_start = match search
            .checked_add(relative)
            .and_then(|n| n.checked_add(open.len()))
        {
            Some(value) => value,
            None => break,
        };
        let Some(close_relative) = text.get(content_start..).and_then(|tail| tail.find(&close))
        else {
            break;
        };
        let close_start = content_start.saturating_add(close_relative);
        let content = text
            .get(content_start..close_start)
            .unwrap_or_default()
            .trim();
        if !content.is_empty() {
            value = Some(content.to_owned());
        }
        search = close_start.saturating_add(close.len());
    }
    value
}

fn parse_messages(
    fs: &dyn pulse_platform::Files,
    path: &Path,
    session: &str,
    details: Option<&Details>,
) -> Vec<AgentUsageRecord> {
    let Some(Value::Array(entries)) = json(fs, path) else {
        return Vec::new();
    };
    if !entries.iter().all(Value::is_object) {
        return Vec::new();
    }
    let mut records = Vec::new();
    for value in &entries {
        let Some(entry) = value.as_object() else {
            continue;
        };
        if entry.get("type").and_then(text) != Some("say") {
            continue;
        }
        if entry.get("say").and_then(text) != Some("api_req_started") {
            continue;
        }
        let Some(timestamp) = entry.get("ts").and_then(|value| timestamp(value, true)) else {
            continue;
        };
        let Some(raw) = entry.get("text").and_then(text) else {
            continue;
        };
        let Ok(Value::Object(usage)) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let tally = TokenTally {
            input: usage.get("tokensIn").and_then(count).unwrap_or(0),
            cache_write: usage.get("cacheWrites").and_then(count).unwrap_or(0),
            cache_read: usage.get("cacheReads").and_then(count).unwrap_or(0),
            output: usage.get("tokensOut").and_then(count).unwrap_or(0),
            ..Default::default()
        };
        if tally.total() <= 0 {
            continue;
        }
        let model_id = entry
            .get("modelInfo")
            .and_then(Value::as_object)
            .and_then(|info| info.get("modelId"))
            .and_then(text);
        let Some(model) = model_id.or_else(|| details.and_then(|d| d.model.as_deref())) else {
            continue;
        };
        records.push(AgentUsageRecord {
            timestamp,
            model: model.to_owned(),
            tally,
            session_id: Some(session.to_owned()),
            session_name: details.and_then(|d| d.agent.clone()),
            title: None,
            project: None,
            deduplication_id: None,
            provider: None,
            unclassified_tokens: 0,
            is_aggregate: false,
            is_partial: false,
        });
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_engine::Instant;
    use pulse_platform::replay::offline;
    use std::collections::BTreeMap;

    // EditorLogReadersCatalogTests.vsCodeInputs
    #[test]
    fn inputs_include_macos_and_remote_roots() {
        let env = offline(PathBuf::from("/Users/test"), Instant::UNIX_EPOCH);
        let variables = BTreeMap::new();
        for (client, extension) in [
            ("roocode", "rooveterinaryinc.roo-cline"),
            ("kilocode", "kilocode.kilo-code"),
            ("cline", "saoudrizwan.claude-dev"),
        ] {
            let roots = inputs(&env, client, &variables);
            for expected in [
                format!(
                    "/Users/test/Library/Application Support/Code/User/globalStorage/{extension}/tasks"
                ),
                format!("/Users/test/.config/Code/User/globalStorage/{extension}/tasks"),
                format!("/Users/test/.vscode-server/data/User/globalStorage/{extension}/tasks"),
            ] {
                assert!(roots.contains(&PathBuf::from(expected)));
            }
        }
    }
}

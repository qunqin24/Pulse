//! Running the tool for the window starter on this computer: an empty folder of
//! Pulse's own, and for Codex the cheapest model in its own list. As the Mac's
//! `WindowStarter`.
use crate::backend::MayStart;
use pulse_engine::window_primer::PrimerOutcome;
use pulse_host::Host;
use pulse_model::ProviderId;
use pulse_native::processes::{Started, Starter};
use pulse_providers::codex_account;
use serde_json::{Map, Value};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// Longer than Codex's own limit on a request, so it only ends a stuck one.
const MODELS_WAIT: Duration = Duration::from_secs(60);

pub(crate) async fn send(
    host: &Host,
    provider: ProviderId,
    may_start: MayStart,
) -> Option<PrimerOutcome> {
    if !may_start() {
        return None;
    }
    let env = host.env();
    // Empty and Pulse's own, so no project's settings are picked up.
    let folder = env.paths.pulse_data().join("Window starter");
    if std::fs::create_dir_all(&folder).is_err() {
        return Some(PrimerOutcome::Failed);
    }
    let tools = host.tools();
    let may = || may_start();
    let started = match provider {
        ProviderId::ClaudeCode => {
            let started = tools
                .start_window(Starter::Claude, None, &folder, &may)
                .await;
            if started.is_some() {
                let claude = env.paths.tool_folder("claude", ".claude");
                remove_empty_project(&project_folder(&claude, &folder));
            }
            started
        }
        ProviderId::Codex => {
            if env.processes.find("codex").is_none() {
                return Some(PrimerOutcome::ToolMissing);
            }
            let reply = tokio::time::timeout(MODELS_WAIT, codex_account::models_reply(env)).await;
            let model = reply.ok().flatten().as_ref().and_then(cheapest_model);
            tools
                .start_window(Starter::Codex, model.as_deref(), &folder, &may)
                .await
        }
        _ => return None,
    };
    started.map(|started| match started {
        Started::Sent => PrimerOutcome::Sent,
        Started::ToolMissing => PrimerOutcome::ToolMissing,
        Started::Failed => PrimerOutcome::Failed,
        Started::TimedOut => PrimerOutcome::TimedOut,
    })
}

/// One named Luna, else one described as fast, efficient or mini; None keeps
/// the default. Read from the list each time because OpenAI renames these.
fn cheapest_model(reply: &Map<String, Value>) -> Option<String> {
    let models = reply
        .get("data")
        .or_else(|| reply.get("result")?.get("data"));
    let offered: Vec<&Value> = models?
        .as_array()?
        .iter()
        .filter(|model| model.get("hidden") != Some(&Value::Bool(true)))
        .collect();
    let text = |model: &Value, key: &str| model.get(key)?.as_str().map(str::to_owned);
    let id = |model: &Value| text(model, "id").or_else(|| text(model, "model"));
    let luna = offered
        .iter()
        .find(|model| id(model).is_some_and(|id| id.to_lowercase().contains("luna")));
    if let Some(luna) = luna {
        return id(luna);
    }
    let light = offered.iter().find(|model| {
        let words = format!(
            "{} {}",
            text(model, "description").unwrap_or_default(),
            id(model).unwrap_or_default()
        )
        .to_lowercase();
        ["fast", "efficient", "mini"]
            .iter()
            .any(|word| words.contains(word))
    });
    light.and_then(|model| id(model))
}

/// Where Claude Code lists a folder it has worked in: its path with everything
/// but letters and digits turned into dashes.
fn project_folder(claude: &Path, folder: &Path) -> PathBuf {
    let name: String = folder
        .to_string_lossy()
        .encode_utf16()
        .map(|unit| match char::from_u32(unit.into()) {
            Some(c) if c.is_ascii_alphanumeric() => c,
            _ => '-',
        })
        .collect();
    claude.join("projects").join(name)
}

/// Claude Code makes a project folder even when told not to keep the session,
/// listed beside the user's real ones. Removed only when it holds no file.
fn remove_empty_project(project: &Path) {
    if holds_no_file(project) {
        // Nothing to say if it stays.
        let _ = std::fs::remove_dir_all(project);
    }
}

/// False when in doubt. A link is taken for a file and not followed.
fn holds_no_file(folder: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    for entry in entries {
        let Ok(entry) = entry else { return false };
        let empty = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if !empty || !holds_no_file(&entry.path()) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cheapest(models: Value) -> Option<String> {
        cheapest_model(json!({ "data": models }).as_object()?)
    }

    #[test]
    fn the_cheapest_model_is_luna_then_a_fast_one_then_none() {
        let current = json!([
            {"id": "gpt-5.6-sol", "description": "Older coding model for complex work."},
            {"id": "gpt-5.6-luna", "description": "Older fast and efficient model."},
        ]);
        assert_eq!(cheapest(current).as_deref(), Some("gpt-5.6-luna"));
        let renamed = json!([
            {"id": "gpt-7-big", "description": "Frontier model."},
            {"model": "gpt-7-swift", "description": "Fast and cheap."},
        ]);
        assert_eq!(cheapest(renamed).as_deref(), Some("gpt-7-swift"));
        let hidden = json!([{"id": "gpt-5.6-luna", "hidden": true, "description": "fast"}]);
        assert_eq!(cheapest(hidden), None);
        assert_eq!(
            cheapest(json!([{"id": "only", "description": "A model."}])),
            None
        );
        assert_eq!(cheapest(json!("nope")), None);
    }

    #[test]
    fn claude_names_the_folder_as_the_mac_has_it() {
        let folder = Path::new(r"C:\Users\me\AppData\Local\Pulse\Window starter");
        assert_eq!(
            project_folder(Path::new("claude"), folder),
            Path::new("claude")
                .join("projects")
                .join("C--Users-me-AppData-Local-Pulse-Window-starter")
        );
    }

    #[test]
    fn only_a_project_with_no_file_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("p");
        std::fs::create_dir_all(project.join("a/b")).unwrap();
        std::fs::write(project.join("a/b/kept"), "x").unwrap();
        remove_empty_project(&project);
        assert!(project.join("a/b/kept").exists());
        std::fs::remove_file(project.join("a/b/kept")).unwrap();
        remove_empty_project(&project);
        assert!(!project.exists() && dir.path().exists());
    }
}

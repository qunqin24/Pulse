//! The extra places the readers have on Windows, and that nowhere else gains any.
use pulse_model::Instant;
use pulse_platform::{
    Env,
    replay::{FixedPaths, WindowsPaths, offline},
};
use pulse_spend::{Environment, inputs};
use std::{path::PathBuf, sync::Arc};

const HOME: &str = "/users/Алиса B";

fn mac() -> Env {
    let mut env = offline(HOME.into(), Instant::UNIX_EPOCH);
    env.paths = Arc::new(FixedPaths {
        home: HOME.into(),
        data: "/data".into(),
        configs: Default::default(),
    });
    env
}

fn windows() -> Env {
    let mut env = mac();
    env.paths = Arc::new(
        WindowsPaths::new(HOME, "/data")
            .moved("gemini", "/d/holder")
            .moved("copilot", "/d/copilot"),
    );
    env
}

fn has(env: &Env, client: &str, path: &str) -> bool {
    let vars = Environment::new();
    inputs(env, client, &vars).contains(&PathBuf::from(HOME).join(path))
}

#[test]
fn windows_places_are_read_on_windows_only() {
    for (client, path) in [
        (
            "cline",
            "AppData/Roaming/Code/User/globalStorage/saoudrizwan.claude-dev/tasks",
        ),
        (
            "cherrystudio",
            "AppData/Roaming/CherryStudio/Data/Agents/.claude/projects",
        ),
        (
            "goose",
            "AppData/Roaming/Block/goose/data/sessions/sessions.db",
        ),
        // Absolute, so joining it to the home folder leaves it as it is.
        ("gemini", "/d/holder/.gemini/tmp"),
        ("copilot", "/d/copilot/session-state"),
        ("cursor", "/data/UsageImports/cursor"),
    ] {
        assert!(has(&windows(), client, path), "{client}: {path}");
        assert!(!has(&mac(), client, path), "{client}: {path}");
    }
}

#[test]
fn without_app_data_folders_nothing_changes() {
    for (client, path) in [
        ("gemini", ".gemini/tmp"),
        ("copilot", ".copilot/session-state"),
        (
            "cursor",
            "Library/Application Support/Pulse/UsageImports/cursor",
        ),
    ] {
        assert!(has(&mac(), client, path), "{client}: {path}");
    }
    // The Mac readers take the variable as the `.gemini` folder itself.
    let vars = Environment::from([("GEMINI_CLI_HOME".to_owned(), "/g".to_owned())]);
    assert!(inputs(&mac(), "gemini", &vars).contains(&PathBuf::from("/g/tmp")));
}

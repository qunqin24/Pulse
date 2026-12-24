use pulse_platform::{Env, Files};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

fn has_conversations(fs: &dyn Files, directory: &Path) -> bool {
    let conversations = directory.join("conversations");
    fs.exists(&conversations) && !fs.is_file(&conversations)
}

fn children(fs: &dyn Files, directory: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<_> = fs
        .list(directory)
        .into_iter()
        .filter(|p| {
            !p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with('.'))
        })
        .collect();
    entries.sort();
    entries
}

pub fn profiles(fs: &dyn Files, folder: &Path) -> Vec<PathBuf> {
    if has_conversations(fs, folder) {
        return vec![folder.to_path_buf()];
    }
    let mut found = Vec::new();
    for slot in children(fs, folder) {
        if has_conversations(fs, &slot) {
            found.push(slot);
        } else if folder.file_name().and_then(|s| s.to_str()) == Some("acpx") {
            let profile = slot.join("antigravity-home/antigravity-acp");
            if has_conversations(fs, &profile) {
                found.push(profile);
            }
        }
    }
    found
}

fn configured(home: &Path, vars: &crate::Environment, key: &str) -> Option<PathBuf> {
    let path = vars.get(key).filter(|v| !v.is_empty())?;
    if let Some(tail) = crate::paths::under_home(path) {
        return Some(home.join(tail));
    }
    is_full(path).then(|| PathBuf::from(path))
}

fn is_full(path: &str) -> bool {
    path.starts_with('/') || Path::new(path).is_absolute()
}

fn import_root(env: &Env, client: &str) -> PathBuf {
    crate::paths::pulse_folder(env.paths.as_ref())
        .join("UsageImports")
        .join(client)
}

fn stored_folders(env: &Env) -> Vec<PathBuf> {
    let path = crate::paths::pulse_folder(env.paths.as_ref()).join("antigravity-folders.json");
    if !env.files.exists(&path) {
        return Vec::new();
    }
    let Some(bytes) = env.files.read(&path) else {
        return Vec::new();
    };
    let Some(paths) = serde_json::from_slice::<Vec<String>>(&bytes).ok() else {
        return Vec::new();
    };
    paths
        .into_iter()
        .filter(|p| is_full(p))
        .map(PathBuf::from)
        .collect()
}

/// A change to the list of added folders, made in Settings.
pub enum Change {
    Add(String),
    Remove(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    NoProfiles,
    Duplicate,
    /// The list could not be read or saved; it is left as it was.
    Unusable,
}

/// The added folders, after `change`. Removing one touches nothing in it
/// (`AntigravityFolderStore`).
pub fn added(env: &Env, change: Option<Change>) -> Result<Vec<PathBuf>, Failure> {
    let file = crate::paths::pulse_folder(env.paths.as_ref()).join("antigravity-folders.json");
    let mut folders: Vec<PathBuf> = if env.files.exists(&file) {
        env.files
            .read(&file)
            .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
            .ok_or(Failure::Unusable)?
            .into_iter()
            .filter(|path| is_full(path))
            .map(PathBuf::from)
            .collect()
    } else {
        Vec::new()
    };
    match change {
        None => return Ok(folders),
        Some(Change::Add(typed)) => {
            // Explorer's "Copy as path" puts quotes around it.
            let typed = typed.trim().trim_matches('"');
            if !is_full(typed) {
                return Err(Failure::NoProfiles);
            }
            let mut folder: PathBuf = Path::new(typed).components().collect();
            if folder.file_name().and_then(|name| name.to_str()) == Some("conversations") {
                folder.pop();
            }
            if folders.contains(&folder) {
                return Err(Failure::Duplicate);
            }
            if profiles(env.files.as_ref(), &folder).is_empty() {
                return Err(Failure::NoProfiles);
            }
            folders.push(folder);
        }
        Some(Change::Remove(folder)) => folders.retain(|kept| *kept != folder),
    }
    let text: Vec<_> = folders.iter().map(|path| path.to_string_lossy()).collect();
    let bytes = serde_json::to_vec(&text).map_err(|_| Failure::Unusable)?;
    let written = file.with_extension("json.new");
    file.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&written, bytes))
        .and_then(|()| std::fs::rename(&written, &file))
        .map_err(|_| Failure::Unusable)?;
    Ok(folders)
}

fn support_path(env: &Env, tail: &str) -> PathBuf {
    crate::paths::application_support(env.paths.home()).join(tail)
}

pub fn discover(env: &Env, home: &Path, root: &Path, vars: &crate::Environment) -> Vec<PathBuf> {
    let fs = env.files.as_ref();
    let mut directories = vec![root.join("antigravity-acp")];
    let gemini = configured(home, vars, "GEMINI_HOME").unwrap_or_else(|| home.join(".gemini"));
    if gemini != root {
        directories.push(gemini.join("antigravity-acp"));
    }

    let claw_home = configured(home, vars, "OPENCLAW_HOME").unwrap_or_else(|| home.to_path_buf());
    let profile = vars
        .get("OPENCLAW_PROFILE")
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    let named = profile.to_lowercase() != "default" && valid_profile_name(&profile);
    let claw = configured(home, vars, "OPENCLAW_STATE_DIR").unwrap_or_else(|| {
        claw_home.join(if named {
            format!(".openclaw-{profile}")
        } else {
            ".openclaw".into()
        })
    });
    directories.push(claw.join("acpx/agy-contained/gemini/antigravity-cli"));

    let trilium = match configured(home, vars, "TRILIUM_DATA_DIR") {
        Some(path) => vec![path],
        None => [home.join("trilium-data"), support_path(env, "trilium-data")]
            .into_iter()
            .chain(env.paths.roaming_data().map(|at| at.join("trilium-data")))
            .collect(),
    };
    directories.extend(
        trilium
            .iter()
            .map(|p| p.join("antigravity-agent/home/antigravity-acp")),
    );

    let t3 = configured(home, vars, "T3CODE_HOME").unwrap_or_else(|| home.join(".t3"));
    for state in ["userdata", "dev"] {
        for profile in children(fs, &t3.join(state).join("providers/antigravity")) {
            let key = profile
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            if key.len() == 64 && key.chars().all(|c| c.is_ascii_hexdigit()) {
                directories.push(profile.join("antigravity-acp"));
            }
        }
    }

    let mut parents = vec![support_path(env, "orca/agy-sessions")];
    if let Some(runner) = configured(home, vars, "PAPERCLIP_RUNNER_HARNESS_STATE_DIR") {
        parents.push(runner.join("acpx"));
    }
    parents.extend(children(fs, &import_root(env, "antigravity-cli")));
    parents.extend(stored_folders(env));

    let mut heard = HashSet::new();
    let mut found: Vec<PathBuf> = directories
        .into_iter()
        .filter(|d| has_conversations(fs, d))
        .collect();
    for parent in parents {
        let resolved = fs.canonical(&parent);
        if !heard.insert(resolved.clone()) {
            continue;
        }
        found.extend(profiles(fs, &resolved));
    }
    found.sort();
    found
}

fn valid_profile_name(profile: &str) -> bool {
    let bytes = profile.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes
            .iter()
            .skip(1)
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
}

pub fn inputs(env: &Env, client: &str, home: &Path, vars: &crate::Environment) -> Vec<PathBuf> {
    let fs = env.files.as_ref();
    let moved = vars
        .get("GEMINI_CLI_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let root = crate::paths::gemini(env.paths.as_ref(), moved);
    let ide = [root.join("antigravity"), root.join("antigravity-ide")];
    let mut directories = Vec::new();
    if client == "antigravity-ide" {
        directories.extend(ide.iter().cloned());
    } else {
        let cli = root.join("antigravity-cli");
        let extra = discover(env, home, &root, vars);
        directories.push(cli.clone());
        if !extra.is_empty() {
            let mut seen: HashSet<PathBuf> = ide
                .iter()
                .chain(std::iter::once(&cli))
                .map(|p| fs.canonical(p))
                .collect();
            for directory in extra {
                let resolved = fs.canonical(&directory);
                if seen.insert(resolved.clone()) {
                    directories.push(resolved);
                }
            }
        }
    }
    directories
        .into_iter()
        .flat_map(|directory| {
            [
                directory.join("conversations"),
                directory.join("conversation_summaries.db"),
                directory.join("conversation_summaries.db-wal"),
                directory.join("annotations"),
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_engine::Instant;
    use pulse_platform::{
        path_text,
        replay::{MemoryFiles, offline},
    };
    use std::sync::Arc;

    fn env_with(files: &[&str]) -> Env {
        let home = PathBuf::from("/home");
        let mut env = offline(home.clone(), Instant::UNIX_EPOCH);
        let mut memory = MemoryFiles::default();
        for file in files {
            memory
                .0
                .insert(home.join(file), (b"x".to_vec(), Instant::UNIX_EPOCH));
        }
        env.paths = Arc::new(pulse_platform::replay::FixedPaths {
            home: home.clone(),
            data: home.join(".pulse"),
            configs: Default::default(),
        });
        env.files = Arc::new(memory);
        env
    }

    #[test]
    fn a_folder_is_added_once_and_only_with_conversations() {
        let root = std::env::temp_dir().join(format!("pulse-folders-{}", std::process::id()));
        let chats = root.join("chats");
        std::fs::create_dir_all(chats.join("one/conversations")).unwrap();
        let mut env = env_with(&[]);
        env.files = Arc::new(pulse_platform::system::SystemFiles);
        env.paths = Arc::new(pulse_platform::replay::FixedPaths {
            home: root.clone(),
            data: root.join("data"),
            configs: Default::default(),
        });
        let add = |text: &str| added(&env, Some(Change::Add(text.into())));
        assert_eq!(add("relative"), Err(Failure::NoProfiles));
        let empty = root.join("empty").display().to_string();
        assert_eq!(add(&empty), Err(Failure::NoProfiles));
        let typed = format!("\"{}\"", chats.join("one").join("conversations").display());
        assert_eq!(add(&typed), Ok(vec![chats.join("one")]));
        assert_eq!(add(&typed), Err(Failure::Duplicate));
        let removed = Change::Remove(chats.join("one"));
        assert_eq!(added(&env, Some(removed)), Ok(Vec::new()));
        assert!(chats.join("one/conversations").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    // AntigravityRootsTests.cli, ide, disjoint, overriddenHome
    #[test]
    fn roots() {
        let env = env_with(&[]);
        let home = Path::new("/home");
        let cli: Vec<_> = inputs(&env, "antigravity-cli", home, &Default::default())
            .into_iter()
            .map(|p| path_text(&p))
            .collect();
        assert_eq!(
            cli,
            [
                "/home/.gemini/antigravity-cli/conversations",
                "/home/.gemini/antigravity-cli/conversation_summaries.db",
                "/home/.gemini/antigravity-cli/conversation_summaries.db-wal",
                "/home/.gemini/antigravity-cli/annotations",
            ]
        );
        let ide: Vec<_> = inputs(&env, "antigravity-ide", home, &Default::default())
            .into_iter()
            .map(|p| path_text(&p))
            .collect();
        assert!(ide.contains(&"/home/.gemini/antigravity/conversations".into()));
        assert!(ide.contains(&"/home/.gemini/antigravity-ide/conversations".into()));
        assert!(!ide.contains(&"/home/.gemini/antigravity-cli/conversations".into()));
        let overridden: Vec<String> = ["antigravity-cli", "antigravity-ide"]
            .into_iter()
            .flat_map(|client| {
                inputs(
                    &env,
                    client,
                    home,
                    &[("GEMINI_CLI_HOME".into(), "/elsewhere".into())].into(),
                )
            })
            .map(|p| path_text(&p))
            .collect();
        assert!(!overridden.is_empty());
        assert!(overridden.iter().all(|p| p.starts_with("/elsewhere/")));
        let cli_set: std::collections::BTreeSet<_> = cli.iter().collect();
        let ide_set: std::collections::BTreeSet<_> = ide.iter().collect();
        assert!(cli_set.is_disjoint(&ide_set));
    }

    #[test]
    fn discovers_configured_hosts() {
        let home = PathBuf::from("/home");
        let mut env = offline(home.clone(), Instant::UNIX_EPOCH);
        let mut memory = MemoryFiles::default();
        let files = [
            (".gemini/antigravity-acp/conversations/a.db", "x"),
            ("standalone/antigravity-acp/conversations/a.db", "x"),
            (
                "notes/antigravity-agent/home/antigravity-acp/conversations/a.db",
                "x",
            ),
            (
                "custom claw/acpx/agy-contained/gemini/antigravity-cli/conversations/a.db",
                "x",
            ),
            (
                "Library/Application Support/orca/agy-sessions/first/conversations/a.db",
                "x",
            ),
            (
                "Library/Application Support/Pulse/UsageImports/antigravity-cli/custom/conversations/a.db",
                "x",
            ),
            (
                "Library/Application Support/Pulse/antigravity-folders.json",
                "[\"/home/Other Host/Chats\"]",
            ),
            ("Other Host/Chats/conversations/a.db", "x"),
            (
                "Runner State/acpx/chat-001/antigravity-home/antigravity-acp/conversations/a.db",
                "x",
            ),
            (
                "Runner State/acpx/chat-002/antigravity-home/antigravity-acp/conversations/a.db",
                "x",
            ),
            (
                "Runner State/acpx/chat-003/another-home/conversations/a.db",
                "x",
            ),
            (
                ".t3/userdata/providers/antigravity/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/antigravity-acp/conversations/a.db",
                "x",
            ),
            (
                ".t3/dev/providers/antigravity/not-a-key/antigravity-acp/conversations/a.db",
                "x",
            ),
        ];
        for (name, text) in files {
            memory.0.insert(
                home.join(name),
                (text.as_bytes().to_vec(), Instant::UNIX_EPOCH),
            );
        }
        env.files = Arc::new(memory);
        let vars: crate::Environment = [
            ("GEMINI_HOME", "/home/standalone"),
            ("OPENCLAW_STATE_DIR", "/home/custom claw"),
            ("TRILIUM_DATA_DIR", "~/notes"),
            ("PAPERCLIP_RUNNER_HARNESS_STATE_DIR", "/home/Runner State"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let found: Vec<String> = discover(&env, &home, &home.join(".gemini"), &vars)
            .into_iter()
            .map(|p| path_text(&p))
            .collect();
        assert_eq!(found.len(), 10, "{found:?}");
        for expected in [
            "/home/.gemini/antigravity-acp",
            "/home/.t3/userdata/providers/antigravity/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/antigravity-acp",
            "/home/Library/Application Support/Pulse/UsageImports/antigravity-cli/custom",
            "/home/Library/Application Support/orca/agy-sessions/first",
            "/home/Other Host/Chats",
            "/home/Runner State/acpx/chat-001/antigravity-home/antigravity-acp",
            "/home/Runner State/acpx/chat-002/antigravity-home/antigravity-acp",
            "/home/custom claw/acpx/agy-contained/gemini/antigravity-cli",
            "/home/notes/antigravity-agent/home/antigravity-acp",
            "/home/standalone/antigravity-acp",
        ] {
            assert!(found.iter().any(|p| p == expected), "missing {expected}");
        }
        let roots = inputs(&env, "antigravity-cli", &home, &Default::default());
        assert!(roots.contains(&home.join(".gemini/antigravity-acp/conversations")));
    }

    // DatabaseLogReadersTests.hostProfiles and antigravityACPLinks
    #[test]
    fn discovers_profiles() {
        let claw = "acpx/agy-contained/gemini/antigravity-cli";
        let trilium = "antigravity-agent/home/antigravity-acp";
        let env = env_with(&[
            &format!(".openclaw/{claw}/conversations/a.db"),
            &format!("trilium-data/{trilium}/conversations/a.db"),
            &format!("Library/Application Support/trilium-data/{trilium}/conversations/a.db"),
            ".gemini/antigravity-acp/conversations/a.db",
            &format!("custom claw/{claw}/conversations/a.db"),
            &format!("notes/{trilium}/conversations/a.db"),
            "standalone/antigravity-acp/conversations/a.db",
            &format!(".openclaw-dev/{claw}/conversations/a.db"),
        ]);
        let home = Path::new("/home");
        let found = discover(&env, home, &home.join(".gemini"), &Default::default());
        let models: Vec<_> = found.iter().map(|p| path_text(p)).collect();
        assert_eq!(
            models,
            [
                "/home/.gemini/antigravity-acp",
                "/home/.openclaw/acpx/agy-contained/gemini/antigravity-cli",
                "/home/Library/Application Support/trilium-data/antigravity-agent/home/antigravity-acp",
                "/home/trilium-data/antigravity-agent/home/antigravity-acp",
            ]
        );
        let found = discover(
            &env,
            home,
            &home.join(".gemini"),
            &[("OPENCLAW_PROFILE".into(), "dev".into())].into(),
        );
        assert!(
            found.contains(&home.join(".openclaw-dev/acpx/agy-contained/gemini/antigravity-cli"))
        );
        assert!(!found.contains(&home.join(".openclaw/acpx/agy-contained/gemini/antigravity-cli")));
    }
}

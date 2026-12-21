use crate::{Environment, Read, Reader, support::*};
use pulse_platform::{Env, Files};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

pub const READER: Reader = Reader {
    clients: &["crush"],
    inputs: Some(inputs),
    read: read,
};

/// The registry candidates — every one watched, so a registry appearing
/// later moves the fingerprint — plus every project database an existing
/// registry references.
fn inputs(env: &Env, _client: &str, vars: &Environment) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(global) = environment(vars, "CRUSH_GLOBAL_DATA") {
        candidates.push(PathBuf::from(global).join("projects.json"));
    }
    candidates.push(
        xdg_data_home(env.paths.home(), vars).join("crush/projects.json"),
    );
    if let Some(local) = environment(vars, "LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("crush/projects.json"));
    }
    candidates.push(env.paths.home().join("AppData/Local/crush/projects.json"));

    for registry in candidates {
        roots.push(registry.clone());
        roots.extend(databases(env.files.as_ref(), &registry));
    }
    roots
}

/// **No records.** Crush reports cost, not tokens, and a cost is not a
/// token count.
fn read(_env: &Env, _client: &str, _roots: &[PathBuf]) -> Read {
    Read::default()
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

/// The database each project in a registry names, with `..` resolved.
fn databases(fs: &dyn Files, registry: &Path) -> Vec<PathBuf> {
    let Some(json) = json(fs, registry).filter(|v| v.is_object()) else {
        return Vec::new();
    };
    let Some(projects) = json.get("projects").and_then(Value::as_array) else {
        return Vec::new();
    };
    if !projects.iter().all(Value::is_object) {
        return Vec::new();
    }
    projects
        .iter()
        .filter_map(|project| {
            let path = project.get("path").and_then(text)?;
            let data_dir = project.get("data_dir").and_then(text)?;
            let directory = if data_dir.starts_with('/') {
                PathBuf::from(data_dir)
            } else {
                PathBuf::from(path).join(data_dir)
            };
            Some(standardized(&directory.join("crush.db")))
        })
        .collect()
}

fn standardized(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() {
                    result.push("..");
                }
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_engine::Instant;
    use pulse_platform::replay::{MemoryFiles, offline};

    #[test]
    fn inputs_declare_registry_and_project_database() {
        let home = PathBuf::from("/home/user");
        let mut env = offline(home.clone(), Instant::UNIX_EPOCH);
        let registry = home.join(".local/share/crush/projects.json");
        let mut fs = MemoryFiles::default();
        fs.0.insert(
            registry.clone(),
            (
                format!(
                    r#"{{"projects":[{{"path":"{}/work","data_dir":"data"}}]}}"#,
                    home.display()
                )
                .into_bytes(),
                Instant::UNIX_EPOCH,
            ),
        );
        env.files = std::sync::Arc::new(fs);
        let roots = inputs(&env, "crush", &Environment::new());
        assert!(roots.contains(&registry));
        assert!(roots.contains(&PathBuf::from("/home/user/work/data/crush.db")));
    }
}

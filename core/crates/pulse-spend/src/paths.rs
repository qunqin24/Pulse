use crate::{Environment, support};
use pulse_platform::{Env, Paths};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

pub fn value(home: &Path, raw: &str) -> Option<PathBuf> {
    match raw.trim() {
        "" => None,
        "~" => Some(home.into()),
        s => Some(under_home(s).map_or_else(|| s.into(), |tail| home.join(tail))),
    }
}
/// What follows `~/`, or `~\` where that separates folders.
pub fn under_home(raw: &str) -> Option<&str> {
    raw.strip_prefix('~')?.strip_prefix(std::path::is_separator)
}
pub fn directory(vars: &Environment, key: &str) -> Option<PathBuf> {
    vars.get(key)
        .and_then(|s| support::non_blank(s))
        .map(PathBuf::from)
}
pub fn xdg_data_home(home: &Path, vars: &Environment) -> PathBuf {
    vars.get("XDG_DATA_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"))
}
pub fn application_support(home: &Path) -> PathBuf {
    home.join("Library/Application Support")
}
/// Pulse's own folder. On Windows it is under `%LOCALAPPDATA%`, not in
/// Application Support.
pub fn pulse_folder(paths: &dyn Paths) -> PathBuf {
    if paths.roaming_data().is_some() {
        paths.pulse_data().to_owned()
    } else {
        application_support(paths.home()).join("Pulse")
    }
}
/// Gemini CLI's `.gemini` folder. On Windows the variable names the folder that
/// holds it, as the tool reads it; elsewhere it is taken as the folder itself,
/// as the Swift readers do.
pub fn gemini(paths: &dyn Paths, moved: Option<PathBuf>) -> PathBuf {
    let home = paths.home();
    if paths.roaming_data().is_some() {
        paths.config("gemini").unwrap_or(home).join(".gemini")
    } else {
        moved.unwrap_or_else(|| home.join(".gemini"))
    }
}
pub fn cwd_values(env: &Env, roots: &[PathBuf]) -> Vec<PathBuf> {
    support::files(env.files.as_ref(), roots, &["jsonl"], &[], &[])
        .into_iter()
        .filter_map(|path| {
            let data = env.files.read(&path)?;
            let row = support::json_lines(&data)
                .find(|row| row.get("type").and_then(|v| v.as_str()) != Some("title"))?;
            if row.get("type")? != "session" {
                return None;
            }
            support::text(row.get("id")?)?;
            support::text(row.get("cwd")?).map(PathBuf::from)
        })
        .collect()
}
fn prime(sessions: PathBuf) -> Vec<PathBuf> {
    let artifacts = sessions
        .parent()
        .unwrap_or(&sessions)
        .join("session-artifacts");
    vec![sessions, artifacts]
}
fn settings(env: &Env, base: &Path) -> Option<Vec<PathBuf>> {
    let data = support::json(env.files.as_ref(), &base.join("settings.json"))?;
    let text = data.get("sessionDir")?.as_str()?;
    Some(prime(if text.is_empty() {
        base.to_owned()
    } else {
        value(env.paths.home(), text)?
    }))
}
pub fn inputs(env: &Env, id: &str, vars: &Environment) -> Vec<PathBuf> {
    let h = env.paths.home();
    let var = |key: &str| vars.get(key).and_then(|s| value(h, s));
    let base = |key: &str, default: &str| directory(vars, key).unwrap_or_else(|| h.join(default));
    let mut roots = match id {
        "pi" | "omp" => vec![h.join(format!(".{id}/agent/sessions"))],
        "senpi" => {
            let mut roots = vec![
                var("SENPI_CODING_AGENT_DIR")
                    .unwrap_or_else(|| h.join(".senpi/agent"))
                    .join("sessions"),
            ];
            roots.extend(var("SENPI_CODING_AGENT_SESSION_DIR"));
            roots.extend(
                cwd_values(env, &roots)
                    .into_iter()
                    .map(|p| p.join(".omo/senpi-task/children")),
            );
            roots
        }
        "kimchi" => vec![
            var("KIMCHI_CODING_AGENT_DIR")
                .unwrap_or_else(|| h.join(".config/kimchi/harness"))
                .join("sessions"),
        ],
        "prime-agent" => {
            let sessions = vars
                .get("PRIME_AGENT_SESSION_DIR")
                .or_else(|| vars.get("PRIME_AGENT_CODING_AGENT_SESSION_DIR"))
                .and_then(|s| value(h, s))
                .unwrap_or_else(|| {
                    var("PRIME_AGENT_CODING_AGENT_DIR")
                        .unwrap_or_else(|| h.join(".prime/agent"))
                        .join("sessions")
                });
            let global = sessions.parent().and_then(|dir| settings(env, dir));
            let mut roots = prime(sessions);
            roots.extend(global.into_iter().flatten());
            for cwd in cwd_values(env, &roots) {
                roots.extend(
                    settings(env, &cwd.join(".prime/agent"))
                        .into_iter()
                        .flatten(),
                );
            }
            roots
        }
        "gemini" => vec![gemini(env.paths.as_ref(), var("GEMINI_CLI_HOME")).join("tmp")],
        "qwen" => vec![h.join(".qwen/projects")],
        "amp" => vec![h.join(".local/share/amp/threads")],
        "droid" => vec![h.join(".factory/sessions")],
        "openclaw" => [".openclaw/agents", ".clawdbot", ".moltbot", ".moldbot"]
            .map(|s| h.join(s))
            .into(),
        "mux" | "augment" | "junie" | "fx" => vec![h.join(format!(".{id}/sessions"))],
        "codebuff" | "freebuff" => directory(
            vars,
            if id == "codebuff" {
                "CODEBUFF_DATA_DIR"
            } else {
                "FREEBUFF_DATA_DIR"
            },
        )
        .map(|p| vec![p])
        .unwrap_or_else(|| {
            ["", "-dev", "-staging"]
                .map(|s| h.join(format!(".config/manicode{s}")))
                .into()
        }),
        "gjc" => {
            let mut r = vec![base("GJC_CODING_AGENT_DIR", ".gjc/agent").join("sessions")];
            r.extend(
                ["GJC_CONFIG_DIR", "PI_CONFIG_DIR"]
                    .into_iter()
                    .filter_map(|k| directory(vars, k))
                    .map(|p| p.join("agent/sessions")),
            );
            r.push(base("XDG_DATA_HOME", ".local/share").join("gjc/sessions"));
            r
        }
        "jcode" => vec![base("JCODE_HOME", ".jcode").join("sessions")],
        "dsh" => vec![base("DSH_HOME", ".dsh").join("sessions")],
        "lmstudio" => vec![base("LM_STUDIO_HOME", ".lmstudio").join("server-logs")],
        "reasonix" => vec![
            directory(vars, "REASONIX_STATE_HOME")
                .unwrap_or_else(|| base("REASONIX_HOME", ".reasonix").join("stats")),
        ],
        "cursor" | "antigravity" | "trae" | "warp" | "hindsight" | "mcode" => {
            let cache = base("TOKSCALE_CONFIG_DIR", ".config/tokscale");
            let mut r = match id {
                "mcode" => vec![h.join(".minimax/v2/sessions"), cache.join("headless/mcode")],
                "hindsight" => vec![base("HINDSIGHT_HOME", ".hindsight").join("usage")],
                "trae" | "antigravity" => vec![cache.join(format!("{id}-cache/sessions"))],
                _ => vec![cache.join(format!("{id}-cache"))],
            };
            r.push(
                pulse_folder(env.paths.as_ref())
                    .join("UsageImports")
                    .join(id),
            );
            return r;
        }
        _ => vec![],
    };
    let mut seen = HashSet::new();
    roots.retain(|p| seen.insert(p.clone()));
    roots
}

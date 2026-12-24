//! Which of the programs Windows lists are Antigravity's language servers, and
//! the token each one takes. The Mac asks `ps` and `lsof` instead.
//!
//! Older builds put the token on the command line. The desktop app now passes
//! it in the environment, which Windows documents no way to read, and its hub
//! server also writes it to a file of its own for its clients,
//! `~/.gemini/antigravity/daemon/hub_<port>.json`. Other tools read it there
//! (Win-CodexBar `hub_daemon.rs`, codex-tools `native_status.rs`, both MIT).
use pulse_platform::{Files, LocalServer};
use serde::Deserialize;
use std::path::Path;

/// `language_server.exe`, or with the system in its name in older builds.
pub(super) const PROGRAM: &str = "language_server";
/// The folder each product is installed in, in the order they are asked. Other
/// editors ship a program of the same name in folders of their own.
const HOMES: [&str; 2] = ["/antigravity/", "/antigravity ide/"];
const FLAG: &str = "--csrf_token";
/// A few hundred bytes; anything much larger is not one.
const LARGEST: u64 = 16 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hub {
    pid: u32,
    https_port: Option<u16>,
    http_port: Option<u16>,
    csrf_token: String,
}

/// What the hub server wrote about itself. Files of earlier runs stay behind,
/// so one counts only when it names this process and a port this process is
/// listening on: the token goes nowhere else.
pub(super) fn published(
    files: &dyn Files,
    home: &Path,
    program: &LocalServer,
) -> Option<(Vec<u16>, String)> {
    let folder = home.join(".gemini").join("antigravity").join("daemon");
    files.list(&folder).into_iter().find_map(|path| {
        let name = path.file_name()?.to_str()?;
        if !(name.starts_with("hub_") && name.ends_with(".json")) {
            return None;
        }
        if files.length(&path)? > LARGEST {
            return None;
        }
        let hub: Hub = serde_json::from_slice(&files.read(&path)?).ok()?;
        let ports: Vec<u16> = [hub.https_port, hub.http_port]
            .into_iter()
            .flatten()
            .filter(|port| program.ports.contains(port))
            .collect();
        (hub.pid == program.id && !hub.csrf_token.is_empty() && !ports.is_empty())
            .then_some((ports, hub.csrf_token))
    })
}

#[derive(Default)]
pub(super) struct Found {
    /// Ports and token, in the order to ask them.
    pub servers: Vec<(Vec<u16>, String)>,
    /// Antigravity runs, but its token is neither on the command line nor in a
    /// file of its own, so it cannot be asked.
    pub withholds_token: bool,
}

pub(super) fn among(
    programs: &[LocalServer],
    published: impl Fn(&LocalServer) -> Option<(Vec<u16>, String)>,
) -> Found {
    let mut found = Found::default();
    for home in HOMES {
        for program in programs {
            if product(program) != Some(home) {
                continue;
            }
            match program.command_line.as_deref().and_then(token) {
                Some(token) if !program.ports.is_empty() => {
                    found.servers.push((program.ports.clone(), token));
                }
                // Started a moment ago, and not listening yet.
                Some(_) => {}
                None => match published(program) {
                    Some(server) => found.servers.push(server),
                    None => found.withholds_token = true,
                },
            }
        }
    }
    found
}

/// The first of the two folders on the way to the program: the IDE has an
/// `antigravity` folder further down as well.
fn product(program: &LocalServer) -> Option<&'static str> {
    let path = program.program.to_string_lossy();
    let path = path.replace('\\', "/").to_lowercase();
    HOMES
        .into_iter()
        .filter_map(|home| Some((path.find(home)?, home)))
        .min()
        .map(|(_, home)| home)
}

/// The value of the flag itself: the server takes others whose names end alike.
fn token(command_line: &str) -> Option<String> {
    let mut words = command_line.split_whitespace();
    let value = words.find_map(|word| match word.strip_prefix(FLAG)? {
        "" => Some(None),
        rest => rest.strip_prefix('=').map(Some),
    })?;
    let token = value.or_else(|| words.next())?.trim_matches('"');
    (!token.is_empty() && !token.starts_with("--")).then(|| token.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::MemoryFiles;

    fn none(_: &LocalServer) -> Option<(Vec<u16>, String)> {
        None
    }

    fn program(path: &str, line: Option<&str>, ports: &[u16]) -> LocalServer {
        LocalServer {
            id: 7,
            program: path.into(),
            command_line: line.map(str::to_owned),
            ports: ports.to_vec(),
        }
    }

    const APP: &str =
        r"C:\Users\me\AppData\Local\Programs\antigravity\resources\bin\language_server.exe";
    const IDE: &str = r"C:\Users\me\AppData\Local\Programs\Antigravity IDE\resources\app\extensions\antigravity\bin\language_server_windows_x64.exe";

    #[test]
    fn only_antigravity_s_own_servers_are_asked() {
        let line = r#""C:\x\language_server.exe" --extension_server_csrf_token no --csrf_token made-up --https_server_port 0"#;
        let found = among(
            &[
                program(IDE, Some("x --csrf_token=ide"), &[3]),
                program(
                    r"C:\Users\me\AppData\Local\Programs\Windsurf\resources\app\extensions\windsurf\bin\language_server_windows_x64.exe",
                    Some("x --csrf_token other"),
                    &[9],
                ),
                program(APP, Some(line), &[1, 2]),
            ],
            none,
        );
        assert!(
            found.servers
                == [
                    (vec![1, 2], "made-up".to_owned()),
                    (vec![3], "ide".to_owned())
                ]
        );
        assert!(!found.withholds_token);
    }

    #[test]
    fn a_token_that_is_not_on_the_command_line_is_said() {
        for line in [
            None,
            Some("x --https_server_port 0"),
            Some("x --csrf_token"),
            Some("x --csrf_token --other"),
            Some("x --csrf_tokens a"),
        ] {
            let found = among(&[program(APP, line, &[1])], none);
            assert!(found.servers.is_empty() && found.withholds_token);
        }
        let starting = among(&[program(APP, Some("x --csrf_token a"), &[])], none);
        assert!(starting.servers.is_empty() && !starting.withholds_token);
        assert!(!among(&[], none).withholds_token);
    }

    fn hubs(files: &[(&str, &str)]) -> MemoryFiles {
        MemoryFiles(
            files
                .iter()
                .map(|(name, body)| {
                    let path = Path::new("/home/me/.gemini/antigravity/daemon").join(name);
                    (path, (body.as_bytes().to_vec(), Default::default()))
                })
                .collect(),
        )
    }

    #[test]
    fn a_hub_server_s_token_is_read_from_its_own_file() {
        let files = hubs(&[
            (
                "hub_1.json",
                r#"{"pid":6,"httpsPort":1,"httpPort":2,"csrfToken":"earlier"}"#,
            ),
            (
                "hub_3.json",
                r#"{"pid":7,"httpsPort":3,"httpPort":4,"csrfToken":"made-up"}"#,
            ),
        ]);
        let running = program(APP, Some("x --standalone --subclient_type hub"), &[2, 3, 4]);
        let found = among(&[running], |program| {
            published(&files, Path::new("/home/me"), program)
        });
        assert!(found.servers == [(vec![3, 4], "made-up".to_owned())]);
        assert!(!found.withholds_token);
    }

    #[test]
    fn a_hub_file_of_another_run_is_not_believed() {
        let running = program(APP, None, &[3, 4]);
        for (name, body) in [
            // Another process, though its ports are the same.
            (
                "hub_3.json",
                r#"{"pid":8,"httpsPort":3,"httpPort":4,"csrfToken":"t"}"#,
            ),
            // The same number given to a new process, on other ports.
            (
                "hub_5.json",
                r#"{"pid":7,"httpsPort":5,"httpPort":6,"csrfToken":"t"}"#,
            ),
            ("hub_3.json", r#"{"pid":7,"httpsPort":3,"csrfToken":""}"#),
            ("hub_3.json", "not json"),
            ("other.json", r#"{"pid":7,"httpsPort":3,"csrfToken":"t"}"#),
        ] {
            assert!(published(&hubs(&[(name, body)]), Path::new("/home/me"), &running).is_none());
        }
        let large = format!(
            r#"{{"pid":7,"httpsPort":3,"csrfToken":"t","x":"{}"}}"#,
            "x".repeat(20_000)
        );
        let files = hubs(&[("hub_3.json", &large)]);
        assert!(published(&files, Path::new("/home/me"), &running).is_none());
    }
}

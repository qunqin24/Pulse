//! Which of the programs Windows lists are Antigravity's language servers, and
//! the token each was started with. The Mac asks `ps` and `lsof` instead.
use pulse_platform::LocalServer;

/// `language_server.exe`, or with the system in its name in older builds.
pub(super) const PROGRAM: &str = "language_server";
/// The folder each product is installed in, in the order they are asked. Other
/// editors ship a program of the same name in folders of their own.
const HOMES: [&str; 2] = ["/antigravity/", "/antigravity ide/"];
const FLAG: &str = "--csrf_token";

#[derive(Default)]
pub(super) struct Found {
    /// Ports and token, in the order to ask them.
    pub servers: Vec<(Vec<u16>, String)>,
    /// Antigravity runs, but its token is not on the command line. Builds that
    /// pass it in the environment cannot be asked: Windows documents no way to
    /// read another program's environment.
    pub withholds_token: bool,
}

pub(super) fn among(programs: &[LocalServer]) -> Found {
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
                None => found.withholds_token = true,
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

    fn program(path: &str, line: Option<&str>, ports: &[u16]) -> LocalServer {
        LocalServer {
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
        let found = among(&[
            program(IDE, Some("x --csrf_token=ide"), &[3]),
            program(
                r"C:\Users\me\AppData\Local\Programs\Windsurf\resources\app\extensions\windsurf\bin\language_server_windows_x64.exe",
                Some("x --csrf_token other"),
                &[9],
            ),
            program(APP, Some(line), &[1, 2]),
        ]);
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
            let found = among(&[program(APP, line, &[1])]);
            assert!(found.servers.is_empty() && found.withholds_token);
        }
        let starting = among(&[program(APP, Some("x --csrf_token a"), &[])]);
        assert!(starting.servers.is_empty() && !starting.withholds_token);
        assert!(!among(&[]).withholds_token);
    }
}

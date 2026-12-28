//! Pulse as Claude Code's status line: a second way to its limits, for when
//! the saved login has expired. Claude Code hands the registered command a JSON
//! text after every answer, with the limits in it. `pulse-json --statusline`
//! keeps those and prints a line back; `claude_code.rs` reads what was kept.
//!
//! This edits another program's settings, so it happens only after the user
//! agrees in the settings window, the line that was there keeps working, and
//! disconnecting puts it back.
use pulse_native::{
    paths::NativePaths,
    settings::{self, Loaded, Settings},
    storage::write_atomic,
};
use pulse_platform::Paths;
use serde_json::{Map, Value, json};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// What tells Pulse's command from another. `claude_code.rs` and the Mac look
/// for the same word.
const MODE: &str = "--statusline";
const PROGRAM: &str = "pulse-json";

/// Why the status line was not changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refused {
    /// The settings file is there and is not JSON that Pulse understands.
    Unreadable,
    /// No one spelling of the program's path works in both shells.
    Path,
    Unwritable,
}

impl Refused {
    pub fn says(self) -> &'static str {
        match self {
            Self::Unreadable => {
                "~/.claude/settings.json couldn't be read, and Pulse won't overwrite a file it doesn't understand. Check it, then connect from Settings."
            }
            Self::Path => {
                "Claude Code can't run a status line from Pulse's folder, because its path has a space or a special character. Move Pulse to another folder, then connect again."
            }
            Self::Unwritable => "Couldn't write Claude Code's settings file.",
        }
    }
}

/// Claude Code's folder, and the command that names this Pulse.
pub struct StatusLine {
    folder: PathBuf,
    command: Option<String>,
}

impl StatusLine {
    /// `program` is `pulse-json.exe`.
    pub fn new(paths: &dyn Paths, program: &str) -> Self {
        Self {
            folder: paths.tool_folder("claude", ".claude"),
            command: command(program, &paths.home().to_string_lossy()),
        }
    }

    fn file(&self) -> PathBuf {
        let file = self.folder.join("settings.json");
        // A link stays one: what it leads to is replaced.
        std::fs::canonicalize(&file).unwrap_or(file)
    }

    /// Claude Code's settings. A file that is not there holds nothing to lose;
    /// one that cannot be read is left alone, or every permission and hook in
    /// it would be gone.
    fn settings(&self) -> Result<Map<String, Value>, Refused> {
        let bytes = match std::fs::read(self.file()) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
            Err(_) => return Err(Refused::Unreadable),
        };
        object(&bytes).ok_or(Refused::Unreadable)
    }

    fn write(&self, settings: &Map<String, Value>) -> Result<(), Refused> {
        let file = self.file();
        // The file as it was before Pulse first touched it.
        let backup = self.folder.join("settings.json.pulse-backup");
        if file.exists() && !backup.exists() && std::fs::copy(&file, &backup).is_err() {
            return Err(Refused::Unwritable);
        }
        let mut text = serde_json::to_vec_pretty(settings).map_err(|_| Refused::Unwritable)?;
        text.push(b'\n');
        if write_atomic(&file, &text) {
            Ok(())
        } else {
            Err(Refused::Unwritable)
        }
    }

    pub fn is_connected(&self) -> bool {
        self.settings()
            .is_ok_and(|settings| settings.get("statusLine").is_some_and(is_pulse))
    }

    /// `keep` is given the line that was there, none for none, before anything
    /// is changed. False from it stops here.
    pub fn connect(&self, keep: impl FnOnce(Option<Value>) -> bool) -> Result<(), Refused> {
        let command = self.command.as_ref().ok_or(Refused::Path)?;
        let mut settings = self.settings()?;
        let before = settings.get("statusLine").cloned();
        if !before.as_ref().is_some_and(is_pulse) && !keep(before) {
            return Err(Refused::Unwritable);
        }
        settings.insert(
            "statusLine".into(),
            json!({ "type": "command", "command": command }),
        );
        self.write(&settings)
    }

    /// Puts back the line that was there. A line that is not Pulse's stays.
    pub fn disconnect(&self, before: Option<&Value>) -> Result<(), Refused> {
        let mut settings = self.settings()?;
        if !settings.get("statusLine").is_some_and(is_pulse) {
            return Ok(());
        }
        match before {
            Some(line) => settings.insert("statusLine".into(), line.clone()),
            None => settings.remove("statusLine"),
        };
        self.write(&settings)
    }

    /// Names this Pulse again after it has been moved. Another computer's
    /// Pulse, in settings that are shared between them, is left alone.
    pub fn mend(&self) {
        let Ok(settings) = self.settings() else {
            return;
        };
        let current = settings.get("statusLine").and_then(command_of);
        if current.is_some_and(|line| {
            line.contains(MODE) && line.contains(PROGRAM) && self.command.as_deref() != Some(line)
        }) {
            let _ = self.connect(|_| true);
        }
    }

    /// Whether the line names this very program, and not another copy.
    fn names_this(&self) -> bool {
        self.settings().is_ok_and(|settings| {
            let current = settings.get("statusLine").and_then(command_of);
            current.is_some() && current == self.command.as_deref()
        })
    }
}

fn object(bytes: &[u8]) -> Option<Map<String, Value>> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    match serde_json::from_slice(bytes) {
        Ok(Value::Object(fields)) => Some(fields),
        _ => None,
    }
}

fn command_of(line: &Value) -> Option<&str> {
    line.get("command")?.as_str()
}

fn is_pulse(line: &Value) -> bool {
    command_of(line).is_some_and(|command| command.contains(MODE))
}

/// Claude Code runs the command in Git Bash where that is installed and in
/// PowerShell where it is not. Only a path without quotes, with forward
/// slashes, works in both. `~` stands for a home folder whose own name would
/// need quotes, such as "John Smith".
fn command(program: &str, home: &str) -> Option<String> {
    let plain = |path: &str| {
        path.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':'))
    };
    let path = program.replace('\\', "/");
    if plain(&path) {
        return Some(format!("{path} {MODE}"));
    }
    let home = home.replace('\\', "/");
    let rest = path.strip_prefix(home.trim_end_matches('/'))?;
    (rest.starts_with('/') && plain(rest)).then(|| format!("~{rest} {MODE}"))
}

/// A percentage. Some versions of Claude Code sent the time of the reset in
/// its place, so nothing past 101 is taken for one.
fn percent(limits: Option<&Value>, key: &str) -> Option<f64> {
    let percent = limits?.get(key)?.get("used_percentage")?.as_f64()?;
    (0. ..=101.).contains(&percent).then_some(percent)
}

/// What Pulse shows when there was no line before: the model and both limits.
fn own_line(told: &Map<String, Value>) -> String {
    let limits = told.get("rate_limits");
    let model = told
        .get("model")
        .and_then(|model| model.get("display_name"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let shown = [("five_hour", "5h"), ("seven_day", "7d")]
        .into_iter()
        .filter_map(|(key, name)| Some(format!("{name} {:.0}%", percent(limits, key)?.round())));
    model
        .into_iter()
        .chain(shown)
        .collect::<Vec<_>>()
        .join("  ·  ")
}

/// The shell Claude Code itself used for this command, for the line it
/// replaced: Git Bash leaves its name in the environment.
#[cfg(windows)]
fn shell(line: &str) -> Command {
    // By hand: Windows would find its own bash.exe, which starts Linux, first.
    let bash = std::env::var_os("MSYSTEM")
        .and_then(|_| std::env::var_os("PATH"))
        .and_then(|path| {
            std::env::split_paths(&path)
                .filter(|folder| {
                    let folder = folder.to_string_lossy().to_lowercase();
                    !folder.contains("system32") && !folder.contains("windowsapps")
                })
                .map(|folder| folder.join("bash.exe"))
                .find(|file| file.is_file())
        });
    let mut command = Command::new(bash.as_deref().unwrap_or(Path::new("powershell.exe")));
    if bash.is_some() {
        command.arg("-c");
    } else {
        command.args(["-NoProfile", "-NonInteractive", "-Command"]);
    }
    command.arg(line);
    command
}

#[cfg(not(windows))]
fn shell(line: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", line]);
    command
}

/// What the user's own line prints for the same input.
fn printed_by(line: &str, input: &[u8]) -> Option<Vec<u8>> {
    let mut running = shell(line)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut into = running.stdin.take()?;
    let input = input.to_vec();
    // Beside reading, or a long input and a long line would wait for each other.
    let feeding = std::thread::spawn(move || {
        let _ = into.write_all(&input);
    });
    let output = running.wait_with_output().ok()?;
    let _ = feeding.join();
    Some(output.stdout)
}

/// Keeps the limits and answers with the line to show. Nothing for an input
/// that makes no sense: this runs in someone's terminal after every answer,
/// where an error would be worse than silence.
fn answer(input: &[u8], folder: &Path, before: Option<&Value>, now: f64) -> Vec<u8> {
    let Some(told) = object(input) else {
        return Vec::new();
    };
    if let Some(limits) = told.get("rate_limits").filter(|limits| limits.is_object()) {
        let kept = json!({ "capturedAt": now, "rate_limits": limits });
        write_atomic(
            &folder.join("pulse-usage.json"),
            kept.to_string().as_bytes(),
        );
    }
    before
        .and_then(command_of)
        .filter(|line| !line.is_empty() && !line.contains(MODE))
        .and_then(|line| printed_by(line, input))
        .unwrap_or_else(|| own_line(&told).into_bytes())
}

fn saved(paths: &NativePaths) -> Settings {
    match settings::load(paths.pulse_data()) {
        Loaded::Read(settings) => *settings,
        Loaded::Missing | Loaded::Unreadable => Settings::default(),
    }
}

/// `pulse-json --statusline`.
pub fn status_line(input: &[u8]) -> Vec<u8> {
    let Some(paths) = NativePaths::discover() else {
        return Vec::new();
    };
    let before = saved(&paths).status_line_before;
    let now = chrono::Utc::now().timestamp_millis() as f64 / 1000.;
    let folder = paths.tool_folder("claude", ".claude");
    answer(input, &folder, before.as_ref(), now)
}

/// `pulse-json --disconnect-statusline`, which the uninstaller runs: Claude
/// Code would otherwise go on calling a program that is gone. False when it
/// still will.
pub fn leave_status_line() -> bool {
    let Some(paths) = NativePaths::discover() else {
        return false;
    };
    let line = StatusLine::new(&paths, &crate::options::integrations::program());
    !line.names_this()
        || line
            .disconnect(saved(&paths).status_line_before.as_ref())
            .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OURS: &str = "C:/Pulse/pulse-json.exe --statusline";

    fn line(folder: &Path) -> StatusLine {
        StatusLine {
            folder: folder.to_owned(),
            command: Some(OURS.into()),
        }
    }

    fn read(folder: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(folder.join("settings.json")).unwrap()).unwrap()
    }

    #[test]
    fn one_spelling_works_in_both_shells() {
        let at = |program: &str, home: &str| command(program, home);
        assert_eq!(
            at(
                r"C:\Users\li\AppData\Local\Programs\Pulse\pulse-json.exe",
                r"C:\Users\li"
            )
            .unwrap(),
            "C:/Users/li/AppData/Local/Programs/Pulse/pulse-json.exe --statusline"
        );
        assert_eq!(
            at(
                r"C:\Users\王 小明\AppData\Pulse\pulse-json.exe",
                r"C:\Users\王 小明\"
            )
            .unwrap(),
            "~/AppData/Pulse/pulse-json.exe --statusline"
        );
        assert_eq!(at(r"D:\My Tools\pulse-json.exe", r"C:\Users\li"), None);
        assert_eq!(
            at(r"C:\Users\a b\My Tools\pulse-json.exe", r"C:\Users\a b"),
            None
        );
        // Another user's folder, which only starts the same.
        assert_eq!(at(r"C:\Users\a bc\pulse-json.exe", r"C:\Users\a b"), None);
    }

    #[test]
    fn the_line_that_was_there_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let mine = json!({ "model": "opus", "statusLine": { "type": "command", "command": "mine", "padding": 2 } });
        std::fs::write(&file, mine.to_string()).unwrap();
        let line = line(dir.path());
        assert!(!line.is_connected());

        let mut before = None;
        let keep = |was: Option<Value>| {
            before = was;
            true
        };
        line.connect(keep).unwrap();
        assert!(line.is_connected() && line.names_this());
        assert_eq!(read(dir.path())["statusLine"]["command"], OURS);
        assert_eq!(read(dir.path())["model"], "opus");
        assert_eq!(before.as_ref(), mine.get("statusLine"));
        let backup = std::fs::read(dir.path().join("settings.json.pulse-backup")).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&backup).unwrap(), mine);

        // Again changes nothing about what is remembered.
        line.connect(|_| panic!("Pulse's own line is not the user's"))
            .unwrap();
        line.disconnect(before.as_ref()).unwrap();
        assert_eq!(read(dir.path()), mine);
        // And a line the user has set since is not Pulse's to take away.
        line.disconnect(None).unwrap();
        assert_eq!(read(dir.path()), mine);
    }

    #[test]
    fn without_a_line_before_it_is_removed_again() {
        let dir = tempfile::tempdir().unwrap();
        let line = line(dir.path());
        line.connect(|before| before.is_none()).unwrap();
        assert!(line.is_connected());
        line.disconnect(None).unwrap();
        assert_eq!(read(dir.path()), json!({}));
    }

    #[test]
    fn a_file_pulse_does_not_understand_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let text = "{ // mine\n \"model\": \"opus\" }";
        std::fs::write(&file, text).unwrap();
        let line = line(dir.path());
        assert_eq!(line.connect(|_| true), Err(Refused::Unreadable));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        // What was there could not be remembered, so it is not replaced.
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(line.connect(|_| false), Err(Refused::Unwritable));
        assert_eq!(read(dir.path()), json!({}));
    }

    #[test]
    fn a_pulse_that_moved_is_named_again_and_a_mac_s_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let set = |command: &str| {
            let text = json!({ "statusLine": { "type": "command", "command": command } });
            std::fs::write(dir.path().join("settings.json"), text.to_string()).unwrap();
            line(dir.path()).mend();
            read(dir.path())["statusLine"]["command"].clone()
        };
        assert_eq!(set("D:/Old/pulse-json.exe --statusline"), OURS);
        let mac = "\"/Applications/Pulse.app/Contents/MacOS/Pulse\" --statusline";
        assert_eq!(set(mac), mac);
        assert_eq!(set("mine"), "mine");
    }

    #[test]
    fn the_limits_are_kept_and_a_line_is_printed() {
        let dir = tempfile::tempdir().unwrap();
        let input = br#"{"model":{"display_name":"Opus"},"rate_limits":{
            "five_hour":{"used_percentage":23.5,"resets_at":1738425600},
            "seven_day":{"used_percentage":1738425600}}}"#;
        let said = answer(input, dir.path(), None, 5.5);
        assert_eq!(String::from_utf8(said).unwrap(), "Opus  ·  5h 24%");
        let kept = std::fs::read(dir.path().join("pulse-usage.json")).unwrap();
        let kept: Value = serde_json::from_slice(&kept).unwrap();
        assert_eq!(kept["capturedAt"], 5.5);
        assert_eq!(kept["rate_limits"]["five_hour"]["used_percentage"], 23.5);

        // An input without limits keeps what was there.
        assert_eq!(answer(br#"{"model":{}}"#, dir.path(), None, 9.), b"");
        assert_eq!(answer(b"nonsense", dir.path(), None, 9.), b"");
        let still = std::fs::read(dir.path().join("pulse-usage.json")).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&still).unwrap()["capturedAt"],
            5.5
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_user_s_own_line_gets_the_same_input() {
        let dir = tempfile::tempdir().unwrap();
        let long = format!("{{\"cwd\":\"{}\"}}", "x".repeat(200_000));
        let own = json!({ "command": "cat" });
        assert_eq!(
            answer(long.as_bytes(), dir.path(), Some(&own), 0.),
            long.as_bytes()
        );
        // One that prints nothing shows nothing: that is the user's choice.
        let silent = json!({ "command": "true" });
        assert_eq!(answer(b"{}", dir.path(), Some(&silent), 0.), b"");
    }
}

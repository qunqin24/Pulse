//! `Processes` for command-line tools on Windows.
//!
//! Only a fixed list of read-only commands can be launched. No output, argument
//! or environment value is ever logged.
use async_trait::async_trait;
#[cfg(windows)]
use pulse_platform::LocalServer;
use pulse_platform::{Command, Output, ProcessError, ProcessSession, Processes};
use std::{
    collections::HashMap,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command as Exec},
    time::timeout,
};

const LIMIT: u64 = 8 * 1024 * 1024;
/// A shim is a few hundred bytes; anything larger is not one.
const SHIM_LIMIT: u64 = 16 * 1024;
/// `agy` starts a browser sign-in when it thinks it is signed out, so it is run
/// only on Windows, where its provider first asks `agy login --status`. The
/// Mac build of this host has none of the Mac app's guard.
const AGY_WITHHELD: bool = !cfg!(windows);

type Result<T> = std::result::Result<T, ProcessError>;

fn failed(_: io::Error) -> ProcessError {
    ProcessError::Failed
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    /// Started by `start_window` only: no provider can name or run it.
    Claude,
    Codex,
    Kiro,
    Agy,
    Dim,
    Bailian,
    Ark,
}

impl Tool {
    /// Providers name a command after the file `find` gave them, so the
    /// launcher's extension may be on it. A path is never a name.
    fn named(command: &str) -> Option<Self> {
        let lower = command.to_ascii_lowercase();
        let name = [".exe", ".cmd", ".bat", ".com"]
            .iter()
            .find_map(|end| lower.strip_suffix(end))
            .unwrap_or(&lower);
        [
            Self::Codex,
            Self::Kiro,
            Self::Agy,
            Self::Dim,
            Self::Bailian,
            Self::Ark,
        ]
        .into_iter()
        .find(|tool| tool.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Kiro => "kiro-cli",
            Self::Agy => "agy",
            Self::Dim => "dim",
            Self::Bailian => "bl",
            Self::Ark => "arkcli",
        }
    }

    /// The exact commands that answer once and exit.
    fn runs(self, args: &[&str]) -> bool {
        match self {
            Self::Agy => matches!(
                args,
                ["--version"]
                    | ["login", "--status"]
                    | ["--log-file", "NUL", "usage", "--output-format", "json"]
            ),
            Self::Dim => matches!(args, ["usage", "--json"]),
            Self::Bailian => matches!(
                args,
                [
                    "usage",
                    "token-plan",
                    "--console-region",
                    "ap-southeast-1",
                    "--console-site",
                    "international",
                    "--output",
                    "json"
                ] | [
                    "usage",
                    "token-plan",
                    "--console-region",
                    "cn-beijing",
                    "--console-site",
                    "domestic",
                    "--output",
                    "json"
                ]
            ),
            Self::Ark => matches!(args, ["usage", "plan", "--format", "json"]),
            Self::Claude | Self::Codex | Self::Kiro => false,
        }
    }

    /// The exact commands that stay open for line-delimited requests.
    fn serves(self, args: &[&str]) -> bool {
        match self {
            Self::Codex => matches!(
                args,
                ["-c", "features.plugins=false", "app-server"] | ["app-server"]
            ),
            Self::Kiro => matches!(
                args,
                ["acp", "--agent-engine", "v3", "--auth-method", "cli"]
            ),
            _ => false,
        }
    }

    /// Their providers tell a missing sign-in from the error text.
    fn keeps_errors(self) -> bool {
        matches!(self, Self::Dim | Self::Bailian | Self::Ark)
    }

    /// As on the Mac, these two get only what they need to find themselves,
    /// their login and the network.
    fn trims_environment(self) -> bool {
        matches!(self, Self::Dim | Self::Bailian)
    }
}

const KEPT: [&str; 29] = [
    "APPDATA",
    "COMSPEC",
    "HOME",
    "HOMEDRIVE",
    "HOMEPATH",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "LOCALAPPDATA",
    "LOGNAME",
    "PATH",
    "PATHEXT",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "TZ",
    "USER",
    "USERNAME",
    "USERPROFILE",
    "WINDIR",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
];

/// An environment whose names ignore case, as on Windows.
struct Vars(Vec<(OsString, OsString)>);

impl Vars {
    fn get(&self, name: &str) -> Option<String> {
        self.0
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .and_then(|(_, value)| value.to_str())
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    }
    fn set(&mut self, name: &str, value: impl Into<OsString>) {
        self.0.retain(|(key, _)| !key.eq_ignore_ascii_case(name));
        self.0.push((name.into(), value.into()));
    }
    fn trim(&mut self) {
        self.0
            .retain(|(key, _)| KEPT.iter().any(|name| key.eq_ignore_ascii_case(name)));
    }
}

/// A full path with a drive or a server. `\tools` and `C:tools` depend on
/// where the process happens to be.
pub(crate) fn windows_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive = bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    drive || path.starts_with(r"\\")
}

/// `PATH` with `PATHEXT`, then where installers put these tools. Never the
/// current folder or a relative entry. Takes the environment and the file test
/// so that it can be checked without Windows.
fn search(
    tool: Tool,
    var: &dyn Fn(&str) -> Option<String>,
    is_file: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let listed = var("PATHEXT").unwrap_or_else(|| ".EXE;.CMD;.BAT".into());
    // Only what can be started without a script host or a shell of our own.
    let extensions: Vec<String> = listed
        .split(';')
        .map(str::to_ascii_lowercase)
        .filter(|end| matches!(end.as_str(), ".com" | ".exe" | ".bat" | ".cmd"))
        .collect();

    // As on the Mac, `ARKCLI_PATH` comes before everything.
    let chosen = var("ARKCLI_PATH").filter(|path| windows_absolute(path) && is_file(path));
    if tool == Tool::Ark && chosen.is_some() {
        return chosen;
    }

    let mut folders: Vec<String> = var("PATH")
        .unwrap_or_default()
        .split(';')
        .map(|entry| entry.trim().trim_matches('"').to_owned())
        .collect();
    let mut under = |root: &str, rest: &str| {
        if let Some(root) = var(root) {
            folders.push(format!(r"{}\{rest}", root.trim_end_matches('\\')));
        }
    };
    match tool {
        // Claude Code's local installation.
        Tool::Claude => under("USERPROFILE", r".claude\local"),
        // Where OpenAI's `install.ps1` puts it.
        Tool::Codex => {
            under("CODEX_INSTALL_DIR", "");
            under("LOCALAPPDATA", r"Programs\OpenAI\Codex\bin");
        }
        // Kiro's MSI.
        Tool::Kiro => under("ProgramFiles", "Kiro-Cli"),
        Tool::Agy => {
            under("LOCALAPPDATA", r"agy\bin");
            under("USERPROFILE", r".gemini\bin");
        }
        Tool::Dim => under("LOCALAPPDATA", r"mise\shims"),
        Tool::Bailian | Tool::Ark => {}
    }
    under("APPDATA", "npm");
    under("USERPROFILE", r".local\bin");
    under("LOCALAPPDATA", &format!(r"Programs\{}", tool.name()));
    under("LOCALAPPDATA", &format!(r"Programs\{}\bin", tool.name()));
    under("LOCALAPPDATA", r"Microsoft\WinGet\Links");
    under("LOCALAPPDATA", r"pnpm");
    under("LOCALAPPDATA", r"Volta\bin");
    under("USERPROFILE", r".bun\bin");
    under("USERPROFILE", r"scoop\shims");

    folders
        .iter()
        .filter(|folder| windows_absolute(folder))
        .flat_map(|folder| {
            let folder = folder.trim_end_matches(['\\', '/']);
            extensions
                .iter()
                .map(move |end| format!(r"{folder}\{}{end}", tool.name()))
        })
        .find(|candidate| is_file(candidate))
}

#[derive(Debug, PartialEq, Eq)]
enum Shim<'a> {
    /// A script for `node`, relative to the shim's folder.
    Node(&'a str),
    /// A program, relative to the shim's folder.
    Program(&'a str),
}

/// What an npm `.cmd` shim starts. Anything with extra flags or settings is not
/// recognised and is left to run as the batch file it is.
fn read_shim(text: &str) -> Option<Shim<'_>> {
    if text.contains("NODE_PATH") {
        return None;
    }
    let mut found = None;
    for line in text.lines() {
        let Some(line) = line.trim_end().strip_suffix("%*") else {
            continue;
        };
        let last = line.rsplit('&').next()?.trim().trim_start_matches('@');
        let quoted = last.strip_suffix('"')?;
        let (head, target) = quoted.rsplit_once('"')?;
        let target = target
            .strip_prefix(r"%dp0%\")
            .or_else(|| target.strip_prefix(r"%~dp0\"))?;
        if target.contains('%') {
            return None;
        }
        let lower = target.to_ascii_lowercase();
        let shim = match head.trim() {
            "" if lower.ends_with(".exe") => Shim::Program(target),
            r#""%_prog%""# | "node" | r#""%~dp0\node.exe""#
                if !lower.ends_with(".exe") && !lower.ends_with(".cmd") =>
            {
                Shim::Node(target)
            }
            _ => return None,
        };
        // The two halves of an `IF` must agree.
        if found.as_ref().is_some_and(|other| other != &shim) {
            return None;
        }
        found = Some(shim);
    }
    found
}

/// Start what an npm shim would start, without `cmd.exe` reading the arguments.
/// Returns the program and the arguments that go before the caller's.
fn unwrap_shim(binary: &Path, path: &str) -> (PathBuf, Vec<PathBuf>) {
    let direct = || (binary.to_owned(), Vec::new());
    let is_cmd = binary
        .extension()
        .is_some_and(|end| end.eq_ignore_ascii_case("cmd"));
    let small = std::fs::metadata(binary).is_ok_and(|meta| meta.len() <= SHIM_LIMIT);
    let Some(folder) = binary.parent().filter(|_| is_cmd && small) else {
        return direct();
    };
    let Ok(text) = std::fs::read_to_string(binary) else {
        return direct();
    };
    let beside = |relative: &str| {
        let mut file = folder.to_owned();
        file.extend(relative.split('\\'));
        file.is_file().then_some(file)
    };
    match read_shim(&text) {
        Some(Shim::Program(relative)) => match beside(relative) {
            Some(program) => (program, Vec::new()),
            None => direct(),
        },
        Some(Shim::Node(relative)) => {
            let node = beside("node.exe").or_else(|| {
                std::env::split_paths(path)
                    .filter(|folder| folder.is_absolute())
                    .map(|folder| folder.join("node.exe"))
                    .find(|node| node.is_file())
            });
            match (node, beside(relative)) {
                (Some(node), Some(script)) => (node, vec![script]),
                _ => direct(),
            }
        }
        None => direct(),
    }
}

/// A tool and everything it starts. A Node launcher can leave a grandchild
/// holding a pipe after it exits, and a cancelled future must stop both.
struct Group {
    // Declared first, so that the tree ends before the child is let go.
    #[cfg(windows)]
    _job: crate::win_job::Job,
    child: Child,
}

impl Group {
    fn spawn(cmd: &mut Exec) -> Result<Self> {
        cmd.kill_on_drop(true).stdout(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(crate::win_job::CREATION_FLAGS);
        let child = cmd.spawn().map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                ProcessError::Missing
            } else {
                failed(e)
            }
        })?;
        Ok(Self {
            // A child that cannot be held is dropped, and so killed, unrun.
            #[cfg(windows)]
            _job: crate::win_job::Job::adopt(&child).map_err(failed)?,
            child,
        })
    }
}

/// Keep the first `ceiling` bytes and drain the rest, so the tool never blocks.
async fn capped(reader: Option<impl AsyncRead + Unpin>, ceiling: usize) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    if let Some(mut reader) = reader {
        (&mut reader)
            .take(ceiling as u64)
            .read_to_end(&mut output)
            .await
            .map_err(failed)?;
        tokio::io::copy(&mut reader, &mut tokio::io::sink())
            .await
            .map_err(failed)?;
    }
    Ok(output)
}

/// Run to the end with no input, within one deadline for output and exit.
pub(crate) async fn collect(
    mut cmd: Exec,
    delay: Duration,
    ceiling: usize,
    keep_errors: bool,
) -> Result<Output> {
    cmd.stdin(Stdio::null()).stderr(if keep_errors {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut group = Group::spawn(&mut cmd)?;
    let stdout = group.child.stdout.take().ok_or(ProcessError::Failed)?;
    let stderr = group.child.stderr.take();
    let run = async {
        let (stdout, stderr, status) = tokio::try_join!(
            capped(Some(stdout), ceiling),
            capped(stderr, ceiling),
            async { group.child.wait().await.map_err(failed) }
        )?;
        Ok(Output {
            exit_code: status.code().unwrap_or(-1),
            stdout,
            stderr,
        })
    };
    timeout(delay, run)
        .await
        .map_err(|_| ProcessError::TimedOut)?
}

pub struct NativeProcesses {
    /// Paths the user or the host chose, by command name. Tried first.
    pub binaries: HashMap<String, PathBuf>,
    /// `Some` replaces the inherited environment as a whole; it is how the
    /// custom proxy reaches a tool.
    pub environment: Option<HashMap<String, String>>,
    pub offline: bool,
}

impl NativeProcesses {
    fn vars(&self) -> Vars {
        Vars(match &self.environment {
            Some(chosen) => chosen
                .iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect(),
            None => std::env::vars_os().collect(),
        })
    }

    fn locate(&self, tool: Tool, vars: &Vars) -> Option<PathBuf> {
        if tool == Tool::Agy && AGY_WITHHELD {
            return None;
        }
        let chosen = self.binaries.get(tool.name());
        if let Some(chosen) = chosen.filter(|file| file.is_absolute() && file.is_file()) {
            return Some(chosen.clone());
        }
        search(tool, &|name| vars.get(name), &|file| {
            Path::new(file).is_file()
        })
        .map(PathBuf::from)
    }

    /// The process for an allowed command, and the empty folder it starts in.
    fn prepare(&self, tool: Tool, arguments: &[String]) -> Result<(Exec, tempfile::TempDir)> {
        // Tools look for project files around the folder they start in.
        let folder = tempfile::tempdir().map_err(failed)?;
        let cmd = self.prepare_in(tool, arguments, folder.path())?;
        Ok((cmd, folder))
    }

    fn prepare_in(&self, tool: Tool, arguments: &[String], folder: &Path) -> Result<Exec> {
        let mut vars = self.vars();
        let binary = self.locate(tool, &vars).ok_or(ProcessError::Missing)?;
        if tool.trims_environment() {
            vars.trim();
        }
        let inherited = vars.get("PATH").unwrap_or_default();
        let (program, leading) = unwrap_shim(&binary, &inherited);
        // A tool's interpreter often sits beside it.
        let folders = binary
            .parent()
            .into_iter()
            .chain(program.parent())
            .map(Path::to_owned)
            .chain(std::env::split_paths(&inherited).filter(|p| p.is_absolute()));
        vars.set(
            "PATH",
            std::env::join_paths(folders).map_err(|_| ProcessError::Failed)?,
        );
        if tool == Tool::Agy {
            // No update in the middle of a read, and no browser for tools that
            // ask this first.
            vars.set("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
            vars.set("BROWSER", "false");
        }
        // Keeps `cmd.exe` in a batch file from looking in the current folder.
        vars.set("NoDefaultCurrentDirectoryInExePath", "1");
        let mut cmd = Exec::new(program);
        cmd.args(leading)
            .args(arguments)
            .env_clear()
            .envs(vars.0)
            .current_dir(folder);
        Ok(cmd)
    }
}

/// The window starter's two tools. This is the one thing Pulse runs that sends
/// something: its arguments are fixed here, and `Processes`, which the providers
/// use, cannot run it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Starter {
    Claude,
    Codex,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Started {
    Sent,
    ToolMissing,
    Failed,
    TimedOut,
}

/// A tool stuck on an unanswered prompt must not hold anything up longer.
const START_DEADLINE: Duration = Duration::from_secs(120);
const START_OUTPUT: usize = 64 * 1024;
const PROMPT: &str = "hi";

/// A model id goes into the arguments, so only a plain one does.
fn plain_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 64
        && model.starts_with(|c: char| c.is_ascii_alphanumeric())
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// As the Mac's `claudeArguments` and `codexArguments`.
fn start_arguments(tool: Starter, model: Option<&str>, folder: &Path) -> Vec<String> {
    let own = |args: &[&str]| args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    match tool {
        Starter::Claude => own(&[
            "-p",
            PROMPT,
            "--model",
            "haiku",
            "--no-session-persistence",
            "--tools",
            "",
            "--strict-mcp-config",
            "--setting-sources",
            "project",
        ]),
        Starter::Codex => {
            let mut args = own(&[
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "-s",
                "read-only",
                "-C",
            ]);
            args.push(folder.to_string_lossy().into_owned());
            args.extend(own(&["-c", "model_reasoning_effort=\"low\""]));
            if let Some(model) = model.filter(|model| plain_model(model)) {
                args.extend(own(&["-m", model]));
            }
            args.push(PROMPT.to_owned());
            args
        }
    }
}

impl NativeProcesses {
    /// Sends one message through the tool, in `folder`, which the caller keeps
    /// empty. None when `may_start` said no, so that nothing was run.
    pub async fn start_window(
        &self,
        tool: Starter,
        model: Option<&str>,
        folder: &Path,
        may_start: &(dyn Fn() -> bool + Send + Sync),
    ) -> Option<Started> {
        let found = match tool {
            Starter::Claude => Tool::Claude,
            Starter::Codex => Tool::Codex,
        };
        let arguments = start_arguments(tool, model, folder);
        let cmd = self.prepare_in(found, &arguments, folder);
        if !may_start() {
            return None;
        }
        let Ok(cmd) = cmd else {
            return Some(Started::ToolMissing);
        };
        Some(
            match collect(cmd, START_DEADLINE, START_OUTPUT, false).await {
                Ok(output) if output.exit_code == 0 => Started::Sent,
                Ok(_) => Started::Failed,
                Err(ProcessError::TimedOut) => Started::TimedOut,
                // It could not be started at all.
                Err(ProcessError::Missing | ProcessError::Failed) => Started::ToolMissing,
            },
        )
    }
}

fn borrowed(arguments: &[String]) -> Vec<&str> {
    arguments.iter().map(String::as_str).collect()
}

#[async_trait]
impl Processes for NativeProcesses {
    #[cfg(windows)]
    async fn local_servers(&self, name: &str) -> Option<Vec<LocalServer>> {
        let name = name.to_ascii_lowercase();
        let found = tokio::task::spawn_blocking(move || crate::win_servers::find(&name)).await;
        Some(found.unwrap_or_default())
    }
    fn network_offline(&self) -> bool {
        self.offline
    }
    fn find(&self, command: &str) -> Option<PathBuf> {
        self.locate(Tool::named(command)?, &self.vars())
    }
    async fn run(&self, command: Command, delay: Duration) -> Result<Output> {
        self.run_bounded(command, delay, LIMIT as usize, &|| true)
            .await
    }
    async fn run_bounded(
        &self,
        command: Command,
        delay: Duration,
        ceiling: usize,
        may_start: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<Output> {
        let tool = Tool::named(&command.command)
            .filter(|tool| tool.runs(&borrowed(&command.arguments)))
            .filter(|tool| !(*tool == Tool::Agy && self.offline))
            .ok_or(ProcessError::Failed)?;
        let (cmd, _folder) = self.prepare(tool, &command.arguments)?;
        if command.stdin.is_some() || !may_start() {
            return Err(ProcessError::Failed);
        }
        collect(
            cmd,
            delay.min(Duration::from_secs(60)),
            ceiling.min(LIMIT as usize),
            tool.keeps_errors(),
        )
        .await
    }
    async fn start(&self, command: Command) -> Result<Box<dyn ProcessSession>> {
        let tool = Tool::named(&command.command)
            .filter(|tool| tool.serves(&borrowed(&command.arguments)))
            .filter(|_| command.stdin.is_none())
            .ok_or(ProcessError::Failed)?;
        let (mut cmd, folder) = self.prepare(tool, &command.arguments)?;
        let mut group = Group::spawn(cmd.stdin(Stdio::piped()).stderr(Stdio::null()))?;
        let input = group.child.stdin.take().ok_or(ProcessError::Failed)?;
        let output = BufReader::new(group.child.stdout.take().ok_or(ProcessError::Failed)?);
        Ok(Box::new(Session {
            group,
            input,
            output,
            status: None,
            _folder: folder,
        }))
    }
}

struct Session {
    group: Group,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    status: Option<i32>,
    // Dropped after the group: Windows cannot remove a folder still in use.
    _folder: tempfile::TempDir,
}

/// One whole line, without its newline. `None` at a clean end of output.
async fn line(
    reader: &mut (impl tokio::io::AsyncBufRead + Unpin + Send),
    limit: u64,
) -> Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let n = reader
        .take(limit + 1)
        .read_until(b'\n', &mut line)
        .await
        .map_err(failed)?;
    if n == 0 {
        return Ok(None);
    }
    if n as u64 > limit || line.pop() != Some(b'\n') {
        return Err(ProcessError::Failed);
    }
    Ok(Some(line))
}

#[async_trait]
impl ProcessSession for Session {
    async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        timeout(Duration::from_secs(20), self.input.write_all(bytes))
            .await
            .map_err(|_| ProcessError::TimedOut)?
            .map_err(failed)
    }
    async fn read_line(&mut self, delay: Duration) -> Result<Option<Vec<u8>>> {
        let next = timeout(delay, line(&mut self.output, LIMIT))
            .await
            .map_err(|_| ProcessError::TimedOut)??;
        if next.is_none() {
            let status = timeout(Duration::from_secs(1), self.group.child.wait())
                .await
                .map_err(|_| ProcessError::TimedOut)?
                .map_err(failed)?;
            self.status = Some(status.code().unwrap_or(-1));
        }
        Ok(next)
    }
    fn exit_code(&self) -> Option<i32> {
        self.status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn command(name: &str, arguments: &[&str]) -> Command {
        Command {
            command: name.into(),
            arguments: arguments.iter().map(|a| (*a).to_owned()).collect(),
            stdin: None,
        }
    }

    fn with(name: &str, file: &Path) -> NativeProcesses {
        NativeProcesses {
            binaries: HashMap::from([(name.to_owned(), file.to_owned())]),
            environment: None,
            offline: false,
        }
    }

    const BL: [&str; 8] = [
        "usage",
        "token-plan",
        "--console-region",
        "cn-beijing",
        "--console-site",
        "domestic",
        "--output",
        "json",
    ];

    #[test]
    fn the_first_message_has_fixed_arguments() {
        let folder = Path::new("starter");
        let claude = start_arguments(Starter::Claude, Some("ignored"), folder);
        assert_eq!(
            claude.join("|"),
            "-p|hi|--model|haiku|--no-session-persistence|--tools||--strict-mcp-config|--setting-sources|project"
        );
        let codex = start_arguments(Starter::Codex, Some("gpt-5.6-luna"), folder);
        assert_eq!(
            codex.join("|"),
            "exec|--ephemeral|--skip-git-repo-check|-s|read-only|-C|starter|-c|model_reasoning_effort=\"low\"|-m|gpt-5.6-luna|hi"
        );
        for odd in ["", "-x", "a b", "a&calc", "a\"b", "%PATH%"] {
            let args = start_arguments(Starter::Codex, Some(odd), folder);
            assert!(!args.iter().any(|arg| arg == "-m"), "{odd}");
        }
        assert!(Tool::named("claude").is_none());
        assert!(!Tool::Claude.runs(&["-p", "hi"]) && !Tool::Claude.serves(&["-p", "hi"]));
    }

    #[tokio::test]
    async fn nothing_is_run_unless_it_may_start() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("claude");
        std::fs::write(&file, "not a program").unwrap();
        let processes = with("claude", &file);
        let start = |may: bool| {
            let (processes, folder) = (&processes, dir.path());
            async move {
                processes
                    .start_window(Starter::Claude, None, folder, &move || may)
                    .await
            }
        };
        assert_eq!(start(false).await, None);
        assert_eq!(start(true).await, Some(Started::ToolMissing));
    }

    #[test]
    fn only_the_fixed_commands_are_allowed() {
        assert!(Tool::Dim.runs(&["usage", "--json"]));
        assert!(Tool::Ark.runs(&["usage", "plan", "--format", "json"]));
        assert!(Tool::Bailian.runs(&BL));
        assert!(Tool::Agy.runs(&["--version"]));
        assert!(Tool::Agy.runs(&["login", "--status"]));
        assert!(Tool::Agy.runs(&["--log-file", "NUL", "usage", "--output-format", "json"]));
        assert!(!Tool::Agy.runs(&["login"]));
        assert!(!Tool::Agy.runs(&["-p", "/usage"]));
        assert!(Tool::Codex.serves(&["app-server"]));
        assert!(Tool::Codex.serves(&["-c", "features.plugins=false", "app-server"]));
        assert!(Tool::Kiro.serves(&["acp", "--agent-engine", "v3", "--auth-method", "cli"]));

        assert!(!Tool::Codex.runs(&["app-server"]));
        assert!(!Tool::Codex.serves(&["exec", "hi"]));
        assert!(!Tool::Dim.runs(&["usage", "--json", "--more"]));
        assert!(!Tool::Ark.runs(&["auth", "login"]));
        assert!(!Tool::Agy.runs(&["-p", "hi"]));
        let mut mixed = BL;
        mixed[5] = "international";
        assert!(!Tool::Bailian.runs(&mixed));

        assert!(Tool::named("Codex.CMD") == Some(Tool::Codex));
        assert!(Tool::named("dim.exe") == Some(Tool::Dim));
        for refused in [
            "security",
            "claude",
            "codex.ps1",
            r"C:\x\codex.exe",
            "/bin/dim",
        ] {
            assert!(Tool::named(refused).is_none());
        }
    }

    fn found(tool: Tool, vars: &[(&str, &str)], files: &[&str]) -> Option<String> {
        let vars: HashMap<_, _> = vars.iter().copied().collect();
        let files: HashSet<_> = files.iter().copied().collect();
        search(
            tool,
            &|name| vars.get(name).map(|v| (*v).to_owned()),
            &|file| files.contains(file),
        )
    }

    #[test]
    fn path_and_pathext_come_before_install_places() {
        let vars = [
            ("PATH", r#".;bin;\rooted;C:\one;"C:\two words\""#),
            ("PATHEXT", ".PS1;.JS;.EXE;.CMD"),
            ("APPDATA", r"C:\u\AppData\Roaming"),
        ];
        let npm = r"C:\u\AppData\Roaming\npm\codex.cmd";
        let two = r"C:\two words\codex.cmd";
        assert_eq!(found(Tool::Codex, &vars, &[npm, two]).as_deref(), Some(two));
        assert_eq!(found(Tool::Codex, &vars, &[npm]).as_deref(), Some(npm));
        // Relative entries, the current folder and script hosts are never used.
        let never = [
            r".\codex.exe",
            r"bin\codex.exe",
            r"\rooted\codex.exe",
            "codex.exe",
            r"C:\one\codex.ps1",
            r"C:\one\codex",
        ];
        assert_eq!(found(Tool::Codex, &vars, &never), None);
    }

    #[test]
    fn each_tool_has_its_documented_place() {
        let vars = [
            ("LOCALAPPDATA", r"C:\L"),
            ("USERPROFILE", r"C:\U"),
            ("ProgramFiles", r"C:\P"),
            ("ARKCLI_PATH", r"C:\own\ark.exe"),
        ];
        for (tool, file) in [
            (Tool::Codex, r"C:\L\Programs\OpenAI\Codex\bin\codex.exe"),
            (Tool::Kiro, r"C:\P\Kiro-Cli\kiro-cli.exe"),
            (Tool::Agy, r"C:\L\agy\bin\agy.exe"),
            (Tool::Dim, r"C:\L\mise\shims\dim.cmd"),
            (Tool::Bailian, r"C:\U\.local\bin\bl.exe"),
            (Tool::Ark, r"C:\own\ark.exe"),
        ] {
            assert_eq!(found(tool, &vars, &[file]).as_deref(), Some(file));
        }
    }

    #[test]
    fn npm_shims_are_read_and_others_left_alone() {
        let current = concat!(
            "@ECHO off\r\nSET \"_prog=node\"\r\n",
            r#"endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\node_modules\@openai\codex\bin\codex.js" %*"#,
        );
        assert_eq!(
            read_shim(current),
            Some(Shim::Node(r"node_modules\@openai\codex\bin\codex.js"))
        );
        let older = concat!(
            "@IF EXIST \"%~dp0\\node.exe\" (\r\n",
            "  \"%~dp0\\node.exe\"  \"%~dp0\\a\\cli.js\" %*\r\n) ELSE (\r\n",
            "  node  \"%~dp0\\a\\cli.js\" %*\r\n)\r\n",
        );
        assert_eq!(read_shim(older), Some(Shim::Node(r"a\cli.js")));
        assert_eq!(
            read_shim(r#""%dp0%\a\bl.exe"   %*"#),
            Some(Shim::Program(r"a\bl.exe"))
        );
        for other in [
            r#"node --flag "%~dp0\a.js" %*"#,
            r#""%_prog%" "%OTHER%\a.js" %*"#,
            "@SET NODE_PATH=x\r\nnode \"%~dp0\\a.js\" %*",
            "@echo off\r\necho %*",
        ] {
            assert_eq!(read_shim(other), None);
        }
    }

    #[test]
    fn a_chosen_environment_replaces_the_inherited_one() {
        let processes = NativeProcesses {
            binaries: HashMap::new(),
            environment: Some(HashMap::from([("Path".into(), "x".into())])),
            offline: false,
        };
        let mut vars = processes.vars();
        assert_eq!(vars.0.len(), 1);
        assert_eq!(vars.get("PATH").as_deref(), Some("x"));
        vars.set("PATH", "y");
        vars.set("OPENAI_API_KEY", "placeholder");
        vars.trim();
        assert_eq!(vars.0.len(), 1);
    }

    #[tokio::test]
    async fn refused_and_missing_commands_never_start() {
        let processes = NativeProcesses {
            binaries: HashMap::new(),
            environment: Some(HashMap::new()),
            offline: false,
        };
        assert!(processes.find("dim").is_none());
        let missing = processes
            .run(command("dim", &["usage", "--json"]), Duration::MAX)
            .await;
        assert!(matches!(missing, Err(ProcessError::Missing)));
        assert!(matches!(
            processes.start(command("codex", &["app-server"])).await,
            Err(ProcessError::Missing)
        ));
        let refused = processes
            .run(command("dim", &["login"]), Duration::MAX)
            .await;
        assert!(matches!(refused, Err(ProcessError::Failed)));
    }

    #[cfg(not(windows))]
    #[tokio::test]
    async fn agy_is_withheld() {
        let me = std::env::current_exe().unwrap();
        let processes = with("agy", &me);
        assert!(processes.find("agy").is_none());
        let out = processes
            .run(command("agy", &["--version"]), Duration::MAX)
            .await;
        assert!(matches!(out, Err(ProcessError::Missing)));
    }

    #[tokio::test]
    async fn a_line_is_whole_or_an_error() {
        let mut reader = BufReader::new(&b"ab\ncd"[..]);
        assert_eq!(line(&mut reader, 8).await, Ok(Some(b"ab".to_vec())));
        assert_eq!(line(&mut reader, 8).await, Err(ProcessError::Failed));
        assert_eq!(line(&mut reader, 8).await, Ok(None));
        let mut long = BufReader::new(&b"abcdef\n"[..]);
        assert_eq!(line(&mut long, 3).await, Err(ProcessError::Failed));
    }

    #[cfg(unix)]
    mod unix {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        fn script(folder: &Path, name: &str, body: &str) -> PathBuf {
            let path = folder.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            path
        }

        #[tokio::test]
        async fn output_is_capped_and_errors_are_kept_only_where_read() {
            let dir = tempfile::tempdir().unwrap();
            let body = "head -c 200000 /dev/zero >&2; head -c 200000 /dev/zero; exit 3";
            let dim = script(dir.path(), "dim", body);
            let out = with("dim", &dim)
                .run_bounded(
                    command("dim", &["usage", "--json"]),
                    Duration::from_secs(5),
                    80,
                    &|| true,
                )
                .await
                .unwrap();
            assert_eq!((out.stdout.len(), out.stderr.len()), (80, 80));
            assert_eq!(out.exit_code, 3);
            let cmd = Exec::new(&dim);
            let out = collect(cmd, Duration::from_secs(5), 80, false)
                .await
                .unwrap();
            assert!(out.stderr.is_empty());
        }

        #[tokio::test]
        async fn deadline_also_applies_after_stdout_is_closed() {
            let dir = tempfile::tempdir().unwrap();
            let dim = script(dir.path(), "dim", "exec 1>&- 2>&-; exec /bin/sleep 10");
            let out = with("dim", &dim)
                .run(
                    command("dim", &["usage", "--json"]),
                    Duration::from_millis(200),
                )
                .await;
            assert!(matches!(out, Err(ProcessError::TimedOut)));
        }

        #[tokio::test]
        async fn a_cancelled_run_never_launches() {
            let dir = tempfile::tempdir().unwrap();
            let dim = script(dir.path(), "dim", "touch \"$0.launched\"");
            let processes = with("dim", &dim);
            let cmd = command("dim", &["usage", "--json"]);
            let out = processes
                .run_bounded(cmd.clone(), Duration::MAX, 8, &|| false)
                .await;
            assert!(out.is_err());
            let input = Command {
                stdin: Some(vec![1]),
                ..cmd
            };
            assert!(processes.run(input, Duration::MAX).await.is_err());
            assert!(!dir.path().join("dim.launched").exists());
        }

        #[tokio::test]
        async fn a_session_answers_line_by_line_and_reports_its_exit() {
            let dir = tempfile::tempdir().unwrap();
            let codex = script(dir.path(), "codex", "read line; echo \"$line\"; exit 9");
            let mut session = with("codex", &codex)
                .start(command("codex", &["app-server"]))
                .await
                .unwrap();
            session.write(b"one\n").await.unwrap();
            let wait = Duration::from_secs(5);
            assert_eq!(session.read_line(wait).await, Ok(Some(b"one".to_vec())));
            assert_eq!(session.read_line(wait).await, Ok(None));
            assert_eq!(session.exit_code(), Some(9));
        }
    }

    // Only cmd.exe, ping and batch files, which every Windows machine has.
    #[cfg(windows)]
    mod windows {
        use super::*;

        fn batch(folder: &Path, name: &str, body: &str) -> PathBuf {
            let path = folder.join(name);
            std::fs::write(&path, format!("@echo off\r\n{body}\r\n")).unwrap();
            path
        }

        /// A batch file whose grandchild leaves `survived` if nothing ends it.
        fn family(folder: &Path, name: &str) -> PathBuf {
            batch(
                folder,
                "child.cmd",
                "echo x> \"%~dp0started\"\r\nping -n 10 127.0.0.1 >nul\r\necho x> \"%~dp0survived\"",
            );
            batch(folder, name, "cmd /d /c \"\"%~dp0child.cmd\"\"")
        }

        async fn assert_gone(folder: &Path) {
            tokio::time::sleep(Duration::from_secs(12)).await;
            assert!(folder.join("started").exists());
            assert!(!folder.join("survived").exists());
        }

        #[tokio::test]
        async fn a_timeout_ends_the_grandchild() {
            let dir = tempfile::tempdir().unwrap();
            let dim = family(dir.path(), "dim.cmd");
            let out = with("dim", &dim)
                .run(command("dim", &["usage", "--json"]), Duration::from_secs(4))
                .await;
            assert!(matches!(out, Err(ProcessError::TimedOut)));
            assert_gone(dir.path()).await;
        }

        #[tokio::test]
        async fn dropping_a_session_ends_the_tree() {
            let dir = tempfile::tempdir().unwrap();
            let codex = family(dir.path(), "codex.cmd");
            let session = with("codex", &codex)
                .start(command("codex", &["app-server"]))
                .await
                .unwrap();
            for _ in 0..100 {
                if dir.path().join("started").exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            drop(session);
            assert_gone(dir.path()).await;
        }

        #[tokio::test]
        async fn output_is_capped() {
            let dir = tempfile::tempdir().unwrap();
            let dim = batch(
                dir.path(),
                "dim.cmd",
                "for /l %%i in (1,1,2000) do echo 0123456789",
            );
            let out = with("dim", &dim)
                .run_bounded(
                    command("dim", &["usage", "--json"]),
                    Duration::from_secs(30),
                    80,
                    &|| true,
                )
                .await
                .unwrap();
            assert_eq!(out.stdout.len(), 80);
            assert_eq!(out.exit_code, 0);
        }

        #[tokio::test]
        async fn a_shim_in_a_folder_with_a_space_gets_its_arguments() {
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().join("with space");
            std::fs::create_dir(&folder).unwrap();
            let dim = batch(&folder, "dim.cmd", "echo %*\r\nexit /b 7");
            let out = with("dim", &dim)
                .run(
                    command("dim", &["usage", "--json"]),
                    Duration::from_secs(30),
                )
                .await
                .unwrap();
            assert_eq!(out.exit_code, 7);
            let text = String::from_utf8_lossy(&out.stdout).replace('"', "");
            assert_eq!(text.trim(), "usage --json");
        }

        #[tokio::test]
        async fn a_missing_tool_is_reported() {
            let dir = tempfile::tempdir().unwrap();
            let mut processes = with("dim", &dir.path().join("dim.exe"));
            processes.environment = Some(HashMap::new());
            let out = processes
                .run(command("dim", &["usage", "--json"]), Duration::from_secs(5))
                .await;
            assert!(matches!(out, Err(ProcessError::Missing)));
        }
    }
}

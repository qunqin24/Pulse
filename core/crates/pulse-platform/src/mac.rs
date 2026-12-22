//! Process transport for the standalone Mac probe. Only the four read-only
//! provider commands below can be launched; the host is a separate binary.
use super::*;
use nix::{
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use std::{io, os::unix::fs::symlink, process::Stdio};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command as Exec},
    time::timeout,
};

const LIMIT: u64 = 8 * 1024 * 1024;
const PROXIES: [&str; 4] = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"];
type Result<T> = std::result::Result<T, ProcessError>;

fn failed(_: io::Error) -> ProcessError {
    ProcessError::Failed
}

// Give each helper a private group. A Node shim can leave a grandchild
// holding a pipe after the leader exits. Also stop it on future cancellation.
struct Group {
    child: Child,
    id: Pid,
}

impl Group {
    fn spawn(cmd: &mut Exec) -> Result<Self> {
        let child = cmd
            .process_group(0)
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    ProcessError::Missing
                } else {
                    failed(e)
                }
            })?;
        let id = child
            .id()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n > 1)
            .ok_or(ProcessError::Failed)?;
        Ok(Self {
            child,
            id: Pid::from_raw(id),
        })
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        let _ = killpg(self.id, Signal::SIGKILL);
        let _ = self.child.try_wait();
    }
}

async fn collect(
    mut cmd: Exec,
    input: Option<Vec<u8>>,
    delay: Duration,
    ceiling: usize,
) -> Result<Output> {
    cmd.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut group = Group::spawn(&mut cmd)?;
    let mut reader = group.child.stdout.take().ok_or(ProcessError::Failed)?;
    let writer = group.child.stdin.take();
    let run = async {
        let write = async {
            if let (Some(mut writer), Some(bytes)) = (writer, input) {
                writer.write_all(&bytes).await.map_err(failed)?;
            }
            Ok(())
        };
        let read = async {
            let mut output = Vec::new();
            (&mut reader)
                .take(ceiling as u64)
                .read_to_end(&mut output)
                .await
                .map_err(failed)?;
            tokio::io::copy(&mut reader, &mut tokio::io::sink())
                .await
                .map_err(failed)?;
            Ok(output)
        };
        let ((), stdout, status) = tokio::try_join!(write, read, async {
            group.child.wait().await.map_err(failed)
        })?;
        Ok(Output {
            exit_code: status.code().unwrap_or(-1),
            stdout,
            stderr: vec![],
        })
    };
    timeout(delay, run)
        .await
        .map_err(|_| ProcessError::TimedOut)?
}

/// Only the sibling shipped by the smoke script handles the private request.
/// Never put JSON (which may include a credential) in argv or an error.
pub async fn host(input: Vec<u8>, delay: Duration) -> Result<Vec<u8>> {
    let binary = std::env::current_exe()
        .map_err(failed)?
        .with_file_name("pulse-smoke-host");
    let out = collect(Exec::new(binary), Some(input), delay, 12 * 1024 * 1024).await?;
    if out.exit_code != 0 {
        return Err(ProcessError::Failed);
    }
    Ok(out.stdout)
}

pub async fn desktop(id: &str) -> Result<Vec<u8>> {
    let binary = std::env::current_exe()
        .map_err(failed)?
        .with_file_name("pulse-desktop");
    let mut cmd = Exec::new(binary);
    cmd.args(["--rust-desktop", id]);
    let out = collect(cmd, None, Duration::from_secs(120), LIMIT as usize).await?;
    if out.exit_code != 0 {
        return Err(ProcessError::Failed);
    }
    Ok(out.stdout)
}

pub struct MacProcesses {
    pub binaries: BTreeMap<String, PathBuf>,
    /// None inherits the system environment, an empty map means direct.
    pub proxy: Option<BTreeMap<String, String>>,
    pub offline: bool,
}

impl MacProcesses {
    fn prepare(&self, command: &Command, opener: Option<&Path>) -> Result<Exec> {
        let binary = self.find(&command.command).ok_or(ProcessError::Missing)?;
        let mut cmd = Exec::new(&binary);
        cmd.args(&command.arguments);
        if let Some(proxy) = &self.proxy {
            for key in PROXIES {
                cmd.env_remove(key).env_remove(key.to_ascii_lowercase());
                if let Some(value) = proxy.get(key) {
                    cmd.env(key, value);
                }
            }
        }
        let path =
            std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into());
        let dirs = opener
            .into_iter()
            .chain(binary.parent())
            .map(Path::to_owned)
            .chain(std::env::split_paths(&path).filter(|p| p.is_absolute()));
        cmd.env(
            "PATH",
            std::env::join_paths(dirs).map_err(|_| ProcessError::Failed)?,
        );
        Ok(cmd)
    }
}

#[async_trait]
impl Processes for MacProcesses {
    fn may_prompt(&self) -> bool {
        true
    }
    fn network_offline(&self) -> bool {
        self.offline
    }
    fn find(&self, command: &str) -> Option<PathBuf> {
        let path = self.binaries.get(command)?;
        match command {
            "security" if path == Path::new("/usr/bin/security") => Some(path.clone()),
            "agy" | "kiro-cli" | "codex" if path.is_absolute() => Some(path.clone()),
            _ => None,
        }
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
        let args = &command.arguments;
        let scratch = match command.command.as_str() {
            "security"
                if args
                    == &[
                        "find-generic-password",
                        "-s",
                        "Claude Code-credentials",
                        "-w",
                    ] =>
            {
                None
            }
            "agy"
                if !self.offline
                    && (args == &["--version"]
                        || args
                            == &[
                                "--log-file",
                                "/dev/null",
                                "-p",
                                "/usage",
                                "--output-format",
                                "json",
                            ]) =>
            {
                let dir = tempfile::tempdir().map_err(failed)?;
                symlink("/usr/bin/true", dir.path().join("open")).map_err(failed)?;
                Some(dir)
            }
            _ => return Err(ProcessError::Failed),
        };
        let mut cmd = self.prepare(&command, scratch.as_ref().map(|d| d.path()))?;
        if let Some(dir) = &scratch {
            cmd.current_dir(dir.path());
        }
        if command.stdin.is_some() || !may_start() {
            return Err(ProcessError::Failed);
        }
        collect(
            cmd,
            None,
            delay.min(Duration::from_secs(60)),
            ceiling.min(LIMIT as usize),
        )
        .await
    }
    async fn start(&self, command: Command) -> Result<Box<dyn ProcessSession>> {
        let args = &command.arguments;
        let allowed = match command.command.as_str() {
            "codex" => {
                args == &["-c", "features.plugins=false", "app-server"] || args == &["app-server"]
            }
            "kiro-cli" => args == &["acp", "--agent-engine", "v3", "--auth-method", "cli"],
            _ => false,
        };
        if !allowed || command.stdin.is_some() {
            return Err(ProcessError::Failed);
        }
        let mut cmd = self.prepare(&command, None)?;
        let mut group = Group::spawn(cmd.stdin(Stdio::piped()))?;
        let input = group.child.stdin.take().ok_or(ProcessError::Failed)?;
        let output = BufReader::new(group.child.stdout.take().ok_or(ProcessError::Failed)?);
        Ok(Box::new(Session {
            group,
            input,
            output,
            status: None,
        }))
    }
}

struct Session {
    group: Group,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    status: Option<i32>,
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
        let mut line = Vec::new();
        let mut stream = (&mut self.output).take(LIMIT + 1);
        let n = timeout(delay, stream.read_until(b'\n', &mut line))
            .await
            .map_err(|_| ProcessError::TimedOut)?
            .map_err(failed)?;
        if n == 0 {
            let status = timeout(Duration::from_secs(1), self.group.child.wait())
                .await
                .map_err(|_| ProcessError::TimedOut)?
                .map_err(failed)?;
            self.status = Some(status.code().unwrap_or(-1));
            return Ok(None);
        }
        if n as u64 > LIMIT || line.pop() != Some(b'\n') {
            return Err(ProcessError::Failed);
        }
        Ok(Some(line))
    }
    fn exit_code(&self) -> Option<i32> {
        self.status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn truncation_drains_both_pipes_and_suppresses_diagnostics() {
        let mut cmd = Exec::new("/bin/sh");
        cmd.args([
            "-c",
            "head -c 200000 /dev/zero >&2; head -c 200000 /dev/zero; exit 3",
        ]);
        let out = collect(cmd, None, Duration::from_secs(5), 80)
            .await
            .unwrap();
        assert_eq!(out.stdout.len(), 80);
        assert!(out.stderr.is_empty());
        assert_eq!(out.exit_code, 3);
    }

    #[tokio::test]
    async fn deadline_also_applies_after_stdout_is_closed() {
        let mut cmd = Exec::new("/bin/sh");
        cmd.args(["-c", "exec 1>&-; exec /bin/sleep 10"]);
        let out = collect(cmd, None, Duration::from_millis(150), 16).await;
        assert!(matches!(out, Err(ProcessError::TimedOut)));
    }

    #[tokio::test]
    async fn bad_arguments_and_offline_or_cancelled_cli_never_launch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agy");
        std::fs::write(&path, "#!/bin/sh\ntouch \"$0.launched\"").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut processes = MacProcesses {
            binaries: BTreeMap::from([("agy".into(), path)]),
            proxy: None,
            offline: true,
        };
        let cmd = Command {
            command: "agy".into(),
            arguments: vec!["--version".into()],
            stdin: None,
        };
        assert!(processes.run(cmd.clone(), Duration::MAX).await.is_err());
        processes.offline = false;
        assert!(
            processes
                .run_bounded(cmd.clone(), Duration::MAX, 1024, &|| false)
                .await
                .is_err()
        );
        let invalid = Command {
            arguments: vec!["login".into()],
            ..cmd
        };
        assert!(processes.run(invalid, Duration::MAX).await.is_err());
        assert!(!dir.path().join("agy.launched").exists());
    }

    #[tokio::test]
    async fn rpc_eof_reports_exit_code_and_rejects_partial_frames() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("codex");
        let processes = MacProcesses {
            binaries: BTreeMap::from([("codex".into(), path.clone())]),
            proxy: Some(BTreeMap::from([(
                "HTTPS_PROXY".into(),
                "http://example.invalid:80".into(),
            )])),
            offline: false,
        };
        let cmd = Command {
            command: "codex".into(),
            arguments: vec!["app-server".into()],
            stdin: None,
        };
        std::fs::write(
            &path,
            "#!/bin/sh\n[ \"$HTTPS_PROXY\" = http://example.invalid:80 ] || exit 1\nexit 9",
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut session = processes.start(cmd.clone()).await.unwrap();
        assert!(
            session
                .read_line(Duration::from_secs(5))
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(session.exit_code(), Some(9));
        std::fs::write(&path, "#!/bin/sh\nprintf '{'").unwrap();
        let mut session = processes.start(cmd).await.unwrap();
        assert_eq!(
            session.read_line(Duration::from_secs(5)).await,
            Err(ProcessError::Failed)
        );
    }
}

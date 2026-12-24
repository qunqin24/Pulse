//! The language server found through the system's own list, as on Windows.
use super::*;
use pulse_platform::{
    LocalServer, Output, Processes, Response,
    replay::{MemoryFiles, ReplayHttp, offline},
};
use std::{path::PathBuf, sync::Arc};

struct Listed(Vec<LocalServer>);

#[async_trait]
impl Processes for Listed {
    async fn local_servers(&self, _: &str) -> Option<Vec<LocalServer>> {
        Some(self.0.clone())
    }
    fn find(&self, _: &str) -> Option<PathBuf> {
        None
    }
    async fn run(&self, _: Command, _: Duration) -> Result<Output, ProcessError> {
        Err(ProcessError::Failed)
    }
}

fn server(line: &str) -> LocalServer {
    LocalServer {
        id: 7,
        program:
            r"C:\Users\me\AppData\Local\Programs\antigravity\resources\bin\language_server.exe"
                .into(),
        command_line: Some(line.into()),
        ports: vec![51_000],
    }
}

/// The request `ask` sends to a port, with the answer to give.
fn answer(
    scheme: &str,
    method: &str,
    reply: Result<Response, Unavailability>,
) -> (pulse_platform::Request, Result<Response, Unavailability>) {
    let mut request = pulse_platform::Request::get(format!(
        "{scheme}://127.0.0.1:51000/exa.language_server_pb.LanguageServerService/{method}"
    ));
    request.method = "POST".into();
    request.headers = [
        ("Content-Type", "application/json"),
        ("x-codeium-csrf-token", "made-up"),
    ]
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .into();
    request.body = Some(b"{}".to_vec());
    (request, reply)
}

fn body(text: &str) -> Result<Response, Unavailability> {
    Ok(Response {
        status: 200,
        headers: Default::default(),
        body: text.into(),
    })
}

async fn read(servers: Vec<LocalServer>, http: ReplayHttp) -> ProviderUsage {
    let mut env = offline("/home/user".into(), Instant::UNIX_EPOCH);
    env.processes = Arc::new(Listed(servers));
    env.http = Arc::new(http);
    let settings = crate::ProviderSettings::new();
    Antigravity
        .fetch(FetchContext {
            account: primary(),
            credential: None,
            server_address: None,
            site: None,
            source: UsageSource::Automatic,
            settings: &settings,
            env: &env,
        })
        .await
}

fn reason(usage: &ProviderUsage) -> Option<Unavailability> {
    match usage.state {
        State::Unavailable { reason } => Some(reason),
        _ => None,
    }
}

#[tokio::test]
async fn a_listed_server_is_asked_with_its_own_token() {
    let quota = r#"{"response":{"groups":[{"displayName":"Gemini Models","buckets":[{"bucketId":"gemini-5h","window":"5h","remainingFraction":0.25}]}]}}"#;
    let http = ReplayHttp::new(vec![
        answer(
            "https",
            "RetrieveUserQuotaSummary",
            Err(Unavailability::Unreachable),
        ),
        answer("http", "RetrieveUserQuotaSummary", body(quota)),
        answer("http", "GetUserStatus", body("{}")),
    ]);
    let usage = read(vec![server("x --csrf_token made-up")], http).await;
    assert_eq!(usage.windows.len(), 1, "{:?}", usage.state);
    assert_eq!(usage.windows[0].used_fraction, 0.75);
}

#[tokio::test]
async fn closed_and_silent_are_told_apart() {
    let closed = read(vec![], ReplayHttp::default()).await;
    assert_eq!(reason(&closed), Some(Unavailability::AntigravityNotRunning));
    let silent = read(vec![server("x")], ReplayHttp::default()).await;
    assert_eq!(
        reason(&silent),
        Some(Unavailability::AntigravityNotAnswering)
    );
}

#[tokio::test]
async fn the_hub_server_is_asked_with_the_token_it_wrote() {
    let quota = r#"{"response":{"groups":[{"displayName":"Gemini Models","buckets":[{"bucketId":"gemini-5h","window":"5h","remainingFraction":0.5}]}]}}"#;
    let http = ReplayHttp::new(vec![
        answer("https", "RetrieveUserQuotaSummary", body(quota)),
        answer("https", "GetUserStatus", body("{}")),
    ]);
    let mut env = offline("/home/user".into(), Instant::UNIX_EPOCH);
    env.processes = Arc::new(Listed(vec![server("x --standalone")]));
    env.http = Arc::new(http);
    env.files = Arc::new(MemoryFiles(
        [(
            PathBuf::from("/home/user/.gemini/antigravity/daemon/hub_51001.json"),
            (
                br#"{"pid":7,"httpsPort":51000,"httpPort":51001,"csrfToken":"made-up"}"#.to_vec(),
                Instant::UNIX_EPOCH,
            ),
        )]
        .into(),
    ));
    let settings = crate::ProviderSettings::new();
    let usage = Antigravity
        .fetch(FetchContext {
            account: primary(),
            credential: None,
            server_address: None,
            site: None,
            source: UsageSource::Automatic,
            settings: &settings,
            env: &env,
        })
        .await;
    assert_eq!(usage.windows.len(), 1, "{:?}", usage.state);
}

/// An `agy` that answers each command with the given exit code and text.
struct Agy {
    version: &'static str,
    signed_in: bool,
    asked: std::sync::Mutex<Vec<String>>,
}

#[async_trait]
impl Processes for Agy {
    async fn local_servers(&self, _: &str) -> Option<Vec<LocalServer>> {
        Some(vec![])
    }
    fn find(&self, _: &str) -> Option<PathBuf> {
        Some("agy.exe".into())
    }
    async fn run(&self, command: Command, _: Duration) -> Result<Output, ProcessError> {
        let line = command.arguments.join(" ");
        self.asked.lock().unwrap().push(line.clone());
        let (exit_code, stdout) = match line.as_str() {
            "--version" => (0, self.version),
            "login --status" => (i32::from(!self.signed_in), ""),
            _ => (
                0,
                r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":0.5}]}]}}}"#,
            ),
        };
        Ok(Output {
            exit_code,
            stdout: stdout.into(),
            stderr: vec![],
        })
    }
}

async fn on_windows(
    version: &'static str,
    signed_in: bool,
    source: UsageSource,
) -> (ProviderUsage, Vec<String>) {
    let agy = Arc::new(Agy {
        version,
        signed_in,
        asked: Default::default(),
    });
    let mut env = offline("/home/user".into(), Instant::UNIX_EPOCH);
    env.os_name = "Windows";
    env.processes = agy.clone();
    let settings = crate::ProviderSettings::new();
    let usage = Antigravity
        .fetch(FetchContext {
            account: primary(),
            credential: None,
            server_address: None,
            site: None,
            source,
            settings: &settings,
            env: &env,
        })
        .await;
    let asked = agy.asked.lock().unwrap().clone();
    (usage, asked)
}

#[tokio::test]
async fn on_windows_usage_is_asked_only_of_a_signed_in_agy() {
    let (usage, asked) = on_windows("1.6.4", true, UsageSource::Tooling).await;
    assert_eq!(usage.windows.len(), 1, "{:?}", usage.state);
    assert_eq!(
        asked,
        [
            "--version",
            "login --status",
            "--log-file NUL usage --output-format json"
        ]
    );

    let (usage, asked) = on_windows("1.6.4", false, UsageSource::Tooling).await;
    assert_eq!(reason(&usage), Some(Unavailability::NotSignedIn));
    assert_eq!(asked, ["--version", "login --status"]);

    // Too old to be asked whether it is signed in.
    let (usage, asked) = on_windows("1.5.27", true, UsageSource::Tooling).await;
    assert_eq!(
        reason(&usage),
        Some(Unavailability::AntigravityCLIOutdatedOnWindows)
    );
    assert_eq!(asked, ["--version"]);
}

#[tokio::test]
async fn on_windows_agy_is_run_only_when_chosen() {
    let (usage, asked) = on_windows("1.6.4", true, UsageSource::Automatic).await;
    assert_eq!(reason(&usage), Some(Unavailability::AntigravityNotRunning));
    assert!(asked.is_empty());
}

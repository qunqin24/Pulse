use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::TimeDelta;
use pulse_model::{Instant, ProviderId, Unavailability, UsageSource};
use pulse_platform::{replay::*, *};
use pulse_providers::ProviderSettings;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

pub type Check<T> = Result<T, String>;
const SAMPLES: &[(&str, &str)] = &[
    (
        "<<NAN_SESSION>>",
        r#"{"pulseSession":1,"browser":"chrome","cookies":[{"name":"session","value":"test-cookie-0001","domain":"nan.builders","hostOnly":false,"path":"/","secure":true},{"name":"dash","value":"test-other-0001","domain":"cloud.nan.builders","hostOnly":true,"path":"/","secure":true},{"name":"api","value":"test-token-0001","domain":"cloud-api.nan.builders","hostOnly":true,"path":"/api/usage","secure":true},{"name":"_ga","value":"test-key-0001","domain":"nan.builders","hostOnly":false,"path":"/","secure":false}]}"#,
    ),
    ("<<AGENT1>>", "PulseTestBrowser/1"),
    ("<<AGENT2>>", "PulseTestBrowser/2"),
    ("<<PASTED_AGENT>>", "PulseTestPasted/1"),
    (
        "<<WINDSURF>>",
        r#"{"devin_session_token":"test-token-0001","devin_auth1_token":"test-key-0002","devin_account_id":"test-user-0001","devin_primary_org_id":"org_test0001"}"#,
    ),
    ("<<BARE_ADDRESS>>", "gateway.invalid/v1"),
    ("<<BLANK>>", " "),
    ("<<EMPTY>>", ""),
    ("<<KEY>>", "test-key-0001"),
    ("<<KEY2>>", "test-key-0002"),
    ("<<TOKEN>>", "test-token-0001"),
    ("<<COOKIE>>", "test-cookie-0001"),
    ("<<ADDRESS>>", "https://gateway.invalid/v1"),
    ("<<HTTP_ADDRESS>>", "http://gateway.invalid"),
    ("<<USER>>", "test-user-0001"),
    ("<<TEAM>>", "test-team-0001"),
    ("<<OTHER>>", "test-other-0001"),
    ("<<ORG>>", "org_test0001"),
    (
        "<<SESSION>>",
        "sample.eyJzdWIiOiJ0ZXN0LXVzZXItMDAwMSIsImV4cCI6MjA1MTIyMjQwMH0.invalid",
    ),
];
pub fn expand(text: &str) -> String {
    SAMPLES
        .iter()
        .fold(text.to_owned(), |s, (k, v)| s.replace(k, v))
}
pub fn expand_json(value: &mut Value) {
    match value {
        Value::String(s) => *s = expand(s),
        Value::Array(items) => items.iter_mut().for_each(expand_json),
        Value::Object(items) => items.values_mut().for_each(expand_json),
        _ => (),
    }
}
fn placeholder(raw: &Option<String>, allowed: &[&str]) -> Check<Option<String>> {
    raw.as_ref()
        .map(|s| {
            if allowed.contains(&s.as_str()) {
                Ok(expand(s))
            } else {
                Err("invalid placeholder".into())
            }
        })
        .transpose()
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scenario {
    pub provider: ProviderId,
    pub description: String,
    pub swift_tests: Vec<String>,
    pub input: Input,
    pub steps: Vec<Step>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    pub account: String,
    credential: Option<String>,
    server_address: Option<String>,
    pub site: Option<String>,
    pub source: UsageSource,
    pub settings: ProviderSettings,
    pub now: Instant,
    pub home: PathBuf,
    files: BTreeMap<PathBuf, Body>,
    #[serde(default)]
    pub processes: Vec<Process>,
}
impl Input {
    pub fn credential(&self, provider: ProviderId) -> Check<Option<String>> {
        if let Some(cookie) = &self.credential {
            if provider == ProviderId::Helmcode && cookie == "<<NAN_SESSION>>" {
                return Ok(Some(expand(cookie)));
            }
            if provider == ProviderId::WorkBuddy
                && matches!(
                    cookie.as_str(),
                    "Cookie: _ga=<<KEY>>; sid=<<COOKIE>>\nUser-Agent: <<PASTED_AGENT>>"
                        | "sid=<<COOKIE>> User-Agent: <<PASTED_AGENT>>"
                )
            {
                return Ok(Some(expand(cookie)));
            }
            if valid_cookie(cookie) {
                return Ok(Some(expand(cookie)));
            }
        }
        placeholder(
            &self.credential,
            &[
                "<<KEY>>",
                "<<KEY2>>",
                "<<TOKEN>>",
                "<<COOKIE>>",
                "<<SESSION>>",
                "<<WINDSURF>>",
                "<<TOKEN>> <<ORG>>",
                "<<TOKEN>> <<TEAM>>",
                "<<TEAM>>:<<KEY>>",
                "<<KEY>>:<<KEY2>>",
                "<<EMPTY>>",
            ],
        )
    }
    pub fn address(&self) -> Check<Option<String>> {
        placeholder(
            &self.server_address,
            &[
                "<<ADDRESS>>",
                "<<HTTP_ADDRESS>>",
                "<<BARE_ADDRESS>>",
                "<<EMPTY>>",
                "<<BLANK>>",
            ],
        )
    }
    pub fn files(&self, fixtures: &Path) -> Check<MemoryFiles> {
        let mut files = MemoryFiles::default();
        for (path, spec) in &self.files {
            if !path.starts_with(&self.home)
                || path
                    .components()
                    .any(|p| p == std::path::Component::ParentDir)
            {
                return Err("virtual path".into());
            }
            files
                .0
                .insert(path.clone(), (spec.bytes(fixtures)?, self.now));
        }
        Ok(files)
    }
}
pub fn valid_cookie(s: &str) -> bool {
    s.split(';').enumerate().all(|(i, part)| {
        let field = if i > 0 {
            part.strip_prefix(' ').unwrap_or(part)
        } else {
            part
        };
        let Some((k, v)) = field.split_once('=') else {
            return false;
        };
        !k.is_empty()
            && k.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            && matches!(
                v,
                "<<COOKIE>>"
                    | "<<TOKEN>>"
                    | "<<SESSION>>"
                    | "<<USER>>"
                    | "<<TEAM>>"
                    | "<<ORG>>"
                    | "<<KEY>>"
            )
    })
}
#[derive(Deserialize)]
pub struct Step {
    #[serde(default)]
    advance: f64,
    pub exchanges: Vec<ExchangeSpec>,
    pub expected: Expected,
}
impl Step {
    pub fn delta(&self) -> Check<TimeDelta> {
        let delay = Duration::try_from_secs_f64(self.advance).map_err(|_| "advance")?;
        TimeDelta::from_std(delay).map_err(|_| "advance".into())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    pub usage: Value,
    #[serde(rename = "creditDays")]
    pub credit_days: Option<Value>,
    pub requests: Vec<RequestSpec>,
    pub processes: Vec<Process>,
    pub memo: BTreeMap<String, String>,
}
#[derive(Deserialize)]
pub struct ExchangeSpec {
    request: RequestSpec,
    response: Reply,
}
impl ExchangeSpec {
    pub fn exchange(&self, fixtures: &Path) -> Check<Exchange> {
        let r = &self.response;
        let response = match (r.status, r.error.as_deref()) {
            (None, Some("unreachable")) => Err(Unavailability::Unreachable),
            (Some(status), None) => Ok(Response {
                status,
                headers: r
                    .headers
                    .iter()
                    .map(|(k, v)| (k.to_ascii_lowercase(), expand(v)))
                    .collect(),
                body: bytes(&r.body, fixtures)?.unwrap_or_default(),
            }),
            _ => return Err("response".into()),
        };
        Ok((self.request.request(fixtures)?, response))
    }
}
#[derive(Deserialize)]
pub struct Reply {
    status: Option<u16>,
    #[serde(default)]
    headers: Headers,
    body: Option<Body>,
    error: Option<String>,
}
#[derive(Deserialize)]
pub struct RequestSpec {
    method: String,
    url: String,
    #[serde(default)]
    headers: Headers,
    body: Option<Body>,
}
impl RequestSpec {
    pub fn request(&self, fixtures: &Path) -> Check<Request> {
        Ok(Request {
            method: self.method.clone(),
            url: expand(&self.url),
            headers: self
                .headers
                .iter()
                .map(|(k, v)| (k.clone(), expand(v)))
                .collect(),
            body: bytes(&self.body, fixtures)?,
            timeout: Duration::from_secs(15),
        })
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Process {
    command: String,
    arguments: Vec<String>,
    stdin: Option<Body>,
    stdout: Option<Body>,
    stderr: Option<Body>,
    exit_code: Option<i32>,
    error: Option<String>,
}
impl Process {
    pub fn command(&self, fixtures: &Path) -> Check<Command> {
        Ok(Command {
            command: expand(&self.command),
            arguments: self.arguments.iter().map(|a| expand(a)).collect(),
            stdin: bytes(&self.stdin, fixtures)?,
        })
    }
    pub fn invocation(&self, fixtures: &Path) -> Check<Invocation> {
        Ok(Invocation {
            command: self.command(fixtures)?,
            duration: Duration::ZERO,
            result: match self.error.as_deref() {
                Some("timedOut") => Err(ProcessError::TimedOut),
                Some("failed") => Err(ProcessError::Failed),
                Some(_) => return Err("process error".into()),
                None => Ok(Output {
                    stdout: bytes(&self.stdout, fixtures)?.unwrap_or_default(),
                    stderr: bytes(&self.stderr, fixtures)?.unwrap_or_default(),
                    exit_code: self.exit_code.ok_or("process exitCode")?,
                }),
            },
        })
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Body {
    Text(String),
    Base64(String),
    Json(Value),
    Fixture(String),
}
fn bytes(body: &Option<Body>, fixtures: &Path) -> Check<Option<Vec<u8>>> {
    body.as_ref().map(|b| b.bytes(fixtures)).transpose()
}
impl Body {
    pub(crate) fn bytes(&self, fixtures: &Path) -> Check<Vec<u8>> {
        match self {
            Self::Text(s) => Ok(expand(s).into_bytes()),
            Self::Base64(s) => STANDARD.decode(s).map_err(|_| "binary input".into()),
            Self::Json(v) => Ok(expand(&v.to_string()).into_bytes()),
            Self::Fixture(name) => {
                if name.contains(['/', '\\', ':']) || name == "." || name == ".." {
                    return Err("fixture path".into());
                }
                let path = fixtures.join(name);
                if path.is_symlink() {
                    return Err("fixture link".into());
                }
                let data = fs::read(path).map_err(|_| "fixture")?;
                Ok(match String::from_utf8(data) {
                    Ok(text) => expand(&text).into_bytes(),
                    Err(binary) => binary.into_bytes(),
                })
            }
        }
    }
}

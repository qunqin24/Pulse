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
    pub fn credential(&self) -> Check<Option<String>> {
        placeholder(
            &self.credential,
            &[
                "<<KEY>>",
                "<<KEY2>>",
                "<<TOKEN>>",
                "<<COOKIE>>",
                "<<SESSION>>",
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
            result: Ok(Output {
                stdout: bytes(&self.stdout, fixtures)?.unwrap_or_default(),
                stderr: bytes(&self.stderr, fixtures)?.unwrap_or_default(),
                exit_code: self.exit_code.ok_or("process exitCode")?,
            }),
        })
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Body {
    Text(String),
    Json(Value),
    Fixture(String),
}
fn bytes(body: &Option<Body>, fixtures: &Path) -> Check<Option<Vec<u8>>> {
    body.as_ref().map(|b| b.bytes(fixtures)).transpose()
}
impl Body {
    fn bytes(&self, fixtures: &Path) -> Check<Vec<u8>> {
        match self {
            Self::Text(s) => Ok(expand(s).into_bytes()),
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

use super::antigravity_servers;
use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Attempt, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageRoute, UsageSource, UsageWindow,
};
use pulse_platform::{Command, ProcessError, Request};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::time::Duration;

pub struct Antigravity;

static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Antigravity,
    display_name: "Antigravity",
    billing: Billing::Subscription,
    icon_resource: "antigravity",
    credential: Credential::LocalLogin,
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::Tooling,
        UsageSource::DesktopApp,
    ],
    sites: &[],
    setup_slug: "antigravity",
    discovery_paths: &[
        "/Applications/Antigravity.app",
        "Applications/Antigravity.app",
    ],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const QUOTA_METHOD: &str = "exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary";
const STATUS_METHOD: &str = "exa.language_server_pb.LanguageServerService/GetUserStatus";
const CSRF_HEADER: &str = "x-codeium-csrf-token";
const ENVIRONMENT_TOKEN: &str = "ANTIGRAVITY_SERVER_CSRF_TOKEN";
const CLI_ARGUMENTS: [&str; 6] = [
    "--log-file",
    "/dev/null",
    "-p",
    "/usage",
    "--output-format",
    "json",
];
const CLI_MINIMUM_VERSION: [i64; 3] = [1, 1, 11];
/// Windows has no `open` to stand in for, so a sign-in is kept away another
/// way: `agy login --status` (1.5.28) says first whether it is signed in, and
/// only then is the `usage` subcommand asked, which starts no turn and, signed
/// out, ends with "Please sign in" (google-antigravity/antigravity-cli#1336).
const CLI_STATUS_ARGUMENTS: [&str; 2] = ["login", "--status"];
const CLI_WINDOWS_ARGUMENTS: [&str; 5] = ["--log-file", "NUL", "usage", "--output-format", "json"];
const CLI_WINDOWS_VERSION: [i64; 3] = [1, 5, 28];
const CLI_VERSION_DEADLINE: Duration = Duration::from_secs(10);
const CLI_DEADLINE: Duration = Duration::from_secs(30);
const CLI_VERSION_CEILING: usize = 4 * 1024;
const CLI_OUTPUT_CEILING: usize = 512 * 1024;

#[derive(Deserialize)]
struct Reply {
    response: Option<QuotaResponse>,
}

#[derive(Deserialize)]
struct QuotaResponse {
    groups: Option<Vec<QuotaGroup>>,
}

#[derive(Deserialize)]
struct QuotaGroup {
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    buckets: Option<Vec<QuotaBucket>>,
}

#[derive(Deserialize)]
struct QuotaBucket {
    #[serde(rename = "bucketId")]
    bucket_id: Option<String>,
    window: Option<String>,
    #[serde(rename = "remainingFraction")]
    remaining_fraction: Option<f64>,
    #[serde(rename = "resetTime")]
    reset_time: Option<String>,
}

#[derive(Deserialize)]
struct StatusReply {
    #[serde(rename = "userStatus")]
    user_status: Option<UserStatus>,
}

#[derive(Deserialize)]
struct UserStatus {
    #[serde(rename = "planStatus")]
    plan_status: Option<PlanStatus>,
    #[serde(rename = "userTier")]
    user_tier: Option<UserTier>,
}

#[derive(Deserialize)]
struct PlanStatus {
    #[serde(rename = "planInfo")]
    plan_info: Option<PlanInfo>,
}

#[derive(Deserialize)]
struct PlanInfo {
    #[serde(rename = "planName")]
    plan_name: Option<String>,
}

#[derive(Deserialize)]
struct UserTier {
    name: Option<String>,
}

#[derive(Deserialize)]
struct CliReply {
    status: Option<String>,
    command: Option<CliCommand>,
}

#[derive(Deserialize)]
struct CliCommand {
    #[serde(rename = "name")]
    _name: Option<String>,
    data: Option<CliUsage>,
}

#[derive(Deserialize)]
struct CliUsage {
    groups: Option<Vec<CliGroup>>,
}

#[derive(Deserialize)]
struct CliGroup {
    name: Option<String>,
    buckets: Option<Vec<CliBucket>>,
}

#[derive(Deserialize)]
struct CliBucket {
    id: Option<String>,
    window: Option<String>,
    #[serde(rename = "remaining_fraction")]
    remaining_fraction: Option<f64>,
    #[serde(rename = "reset_time")]
    reset_time: Option<String>,
}

enum CliAnswer {
    Windows(Vec<UsageWindow>),
    NoLimits,
    Failed(Unavailability),
    NotAsked(Unavailability),
}

#[derive(Clone, Copy)]
enum Scheme {
    Https,
    Http,
}

impl Scheme {
    fn as_str(self) -> &'static str {
        match self {
            Self::Https => "https",
            Self::Http => "http",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Failure {
    WrongPort,
    Refused,
    Unreadable,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RunFailure {
    CouldNotStart,
    TimedOut,
    Exited,
}

struct Server {
    ports: Vec<i64>,
    token: String,
}

fn primary() -> AccountKey {
    AccountKey::primary(ProviderId::Antigravity)
}

fn unavailable(reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(primary(), reason)
}

fn recording(mut usage: ProviderUsage, route: UsageRoute, earlier: &[Attempt]) -> ProviderUsage {
    usage.origin = if usage.reports_something() {
        Some(route)
    } else {
        None
    };
    let mut attempts = earlier.to_vec();
    attempts.push(Attempt {
        route,
        state: usage.state,
        discarded_for_account_mismatch: false,
    });
    usage.attempts = attempts;
    usage
}

fn is_swift_whitespace(c: char) -> bool {
    c == '\t'
        || matches!(
            c as u32,
            0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
        )
}

fn is_swift_whitespace_or_newline(c: char) -> bool {
    is_swift_whitespace(c) || matches!(c as u32, 0x0A..=0x0D | 0x85 | 0x2028 | 0x2029)
}

fn parse_date(text: &str) -> Option<Instant> {
    // ISO8601DateFormatter with `.withInternetDateTime` has no fractional
    // seconds option; fractional stamps are declined.
    if text.contains('.') {
        return None;
    }
    let (date_text, rest) = text.split_once('T')?;
    let mut date_parts = date_text.split('-');
    let year: i32 = date_parts.next()?.parse().ok()?;
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() {
        return None;
    }
    let date = chrono::NaiveDate::from_ymd_opt(year, month, day)?;
    let (time_text, offset_seconds) =
        if let Some(time) = rest.strip_suffix('Z').or_else(|| rest.strip_suffix('z')) {
            (time, 0i64)
        } else {
            let zone_index = rest.rfind(['+', '-'])?;
            let (time, zone_with_sign) = rest.split_at(zone_index);
            let sign = if zone_with_sign.starts_with('-') {
                -1
            } else {
                1
            };
            let zone = zone_with_sign.get(1..)?;
            let (hours, minutes) = if let Some((hours, minutes)) = zone.split_once(':') {
                (hours.parse::<i64>().ok()?, minutes.parse::<i64>().ok()?)
            } else if zone.len() == 4 {
                (
                    zone.get(..2)?.parse::<i64>().ok()?,
                    zone.get(2..)?.parse::<i64>().ok()?,
                )
            } else {
                return None;
            };
            if hours > 23 || minutes > 59 {
                return None;
            }
            (time, sign * (hours * 3_600 + minutes * 60))
        };
    let mut time_parts = time_text.split(':');
    let hour: u32 = time_parts.next()?.parse().ok()?;
    let minute: u32 = time_parts.next()?.parse().ok()?;
    let second: u32 = time_parts.next()?.parse().ok()?;
    if time_parts.next().is_some() {
        return None;
    }
    let time = chrono::NaiveTime::from_hms_opt(hour, minute, second)?;
    let naive = chrono::NaiveDateTime::new(date, time);
    let utc = naive.checked_sub_signed(chrono::TimeDelta::seconds(offset_seconds))?;
    Some(DateTime::from_naive_utc_and_offset(utc, Utc))
}

fn model_group(name: Option<&str>) -> Option<String> {
    let name = name?.trim_matches(is_swift_whitespace);
    if name.is_empty() {
        return None;
    }
    let words: Vec<&str> = name.split(' ').filter(|word| !word.is_empty()).collect();
    if words.len() > 1
        && words
            .last()
            .is_some_and(|word| word.to_lowercase() == "models")
    {
        let kept: Vec<&str> = words.iter().take(words.len() - 1).copied().collect();
        Some(kept.join(" "))
    } else {
        Some(name.to_owned())
    }
}

fn window_length(window: Option<&str>) -> Option<(Kind, i64)> {
    let window = window?.to_lowercase();
    match window.as_str() {
        "5h" => return Some((Kind::FiveHour, 5 * 3_600)),
        "weekly" => return Some((Kind::Weekly, 7 * 86_400)),
        "daily" => return Some((Kind::Other { seconds: 86_400 }, 86_400)),
        "monthly" => {
            return Some((
                Kind::Other {
                    seconds: 30 * 86_400,
                },
                30 * 86_400,
            ));
        }
        _ => {}
    }
    let (index, unit) = window.char_indices().next_back()?;
    let prefix = window.get(..index)?;
    let count: i64 = prefix.parse().ok()?;
    if count <= 0 {
        return None;
    }
    match unit {
        'h' => {
            let seconds = count.checked_mul(3_600)?;
            let kind = if count == 5 {
                Kind::FiveHour
            } else {
                Kind::Other { seconds }
            };
            Some((kind, seconds))
        }
        'd' => {
            let seconds = count.checked_mul(86_400)?;
            let kind = if count == 7 {
                Kind::Weekly
            } else {
                Kind::Other { seconds }
            };
            Some((kind, seconds))
        }
        _ => None,
    }
}

fn window_from_bucket(bucket: &QuotaBucket, scope: Option<String>) -> Option<UsageWindow> {
    let id = bucket.bucket_id.as_ref()?;
    let remaining = bucket.remaining_fraction?;
    let (kind, seconds) = window_length(bucket.window.as_deref())?;
    let used = (1.0 - remaining).clamp(0.0, 1.0);
    let mut window = UsageWindow::new(
        id.clone(),
        kind,
        used,
        seconds,
        bucket.reset_time.as_deref().and_then(parse_date),
    );
    window.scope = scope;
    window.is_exhausted = remaining <= 0.0;
    Some(window)
}

pub(crate) fn desktop_windows(data: &[u8]) -> Option<Vec<UsageWindow>> {
    Some(windows_from_reply(&serde_json::from_slice(data).ok()?))
}

fn windows_from_reply(reply: &Reply) -> Vec<UsageWindow> {
    let mut windows = vec![];
    let Some(response) = &reply.response else {
        return windows;
    };
    let Some(groups) = &response.groups else {
        return windows;
    };
    for group in groups {
        let scope = model_group(group.display_name.as_deref());
        let mut group_windows = vec![];
        if let Some(buckets) = &group.buckets {
            for bucket in buckets {
                if let Some(window) = window_from_bucket(bucket, scope.clone()) {
                    group_windows.push(window);
                }
            }
        }
        group_windows.sort_by_key(|window| window.window_seconds);
        windows.extend(group_windows);
    }
    windows
}

fn windows_from_cli(usage: &CliUsage) -> Vec<UsageWindow> {
    let groups = usage.groups.as_deref().unwrap_or(&[]);
    let converted: Vec<QuotaGroup> = groups
        .iter()
        .map(|group| QuotaGroup {
            display_name: group.name.clone(),
            buckets: Some(
                group
                    .buckets
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .map(|bucket| QuotaBucket {
                        bucket_id: bucket.id.clone(),
                        window: bucket.window.clone(),
                        remaining_fraction: bucket.remaining_fraction,
                        reset_time: bucket.reset_time.clone(),
                    })
                    .collect(),
            ),
        })
        .collect();
    let reply = Reply {
        response: Some(QuotaResponse {
            groups: Some(converted),
        }),
    };
    windows_from_reply(&reply)
}

fn plan_from(data: &[u8]) -> Option<String> {
    let reply: StatusReply = serde_json::from_slice(data).ok()?;
    let status = reply.user_status?;
    let trimmed = |name: Option<&str>| -> Option<String> {
        let name = name?.trim_matches(is_swift_whitespace);
        if name.is_empty() {
            return None;
        }
        for prefix in ["Google AI ", "Google One AI "] {
            if name.starts_with(prefix) && name.chars().count() > prefix.chars().count() {
                if let Some(rest) = name.strip_prefix(prefix) {
                    return Some(rest.to_owned());
                }
            }
        }
        Some(name.to_owned())
    };
    trimmed(
        status
            .user_tier
            .as_ref()
            .and_then(|tier| tier.name.as_deref()),
    )
    .or_else(|| {
        trimmed(
            status
                .plan_status
                .as_ref()
                .and_then(|plan_status| plan_status.plan_info.as_ref())
                .and_then(|plan_info| plan_info.plan_name.as_deref()),
        )
    })
}

fn at_least(printed: &str, version: [i64; 3]) -> bool {
    let text = printed.trim_matches(is_swift_whitespace_or_newline);
    let parts: Vec<Option<i64>> = text
        .split('.')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_numeric()).collect();
            if digits.is_empty() {
                return None;
            }
            digits.parse::<i64>().ok()
        })
        .collect();
    if parts.len() < 2 || parts.iter().any(Option::is_none) {
        return false;
    }
    let numbers: Vec<i64> = parts.into_iter().flatten().collect();
    for (index, minimum) in version.iter().enumerate() {
        let value = numbers.get(index).copied().unwrap_or(0);
        if value != *minimum {
            return value > *minimum;
        }
    }
    true
}

#[allow(dead_code)] // The process interface has no environment or working-directory fields.
fn cli_environment(
    binary: &str,
    inherited: &BTreeMap<String, String>,
    opener_folder: Option<&str>,
) -> BTreeMap<String, String> {
    let mut environment = inherited.clone();
    let folder = binary
        .rsplit_once('/')
        .map(|(dir, _)| if dir.is_empty() { "/" } else { dir })
        .unwrap_or("");
    let path = environment
        .get("PATH")
        .cloned()
        .unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into());
    let mut parts = vec![folder.to_owned()];
    parts.extend(
        path.split(':')
            .filter(|entry| *entry != folder)
            .map(str::to_owned),
    );
    environment.insert("PATH".into(), parts.join(":"));
    if let Some(open_folder) = opener_folder {
        if let Some(path) = environment.get("PATH").cloned() {
            environment.insert("PATH".into(), format!("{open_folder}:{path}"));
        }
    }
    environment
}

fn environment_value(name: &str, record: &[u8]) -> Option<String> {
    if record.len() <= 4 {
        return None;
    }
    let prefix_bytes = record.get(..4)?;
    let argc_bytes: [u8; 4] = prefix_bytes.try_into().ok()?;
    let argc = i32::from_le_bytes(argc_bytes);
    let mut index = 4usize;
    let skip_string = |index: &mut usize| {
        while record.get(*index).is_some_and(|byte| *byte != 0) {
            *index += 1;
        }
        *index += 1;
    };
    skip_string(&mut index);
    while record.get(index) == Some(&0) {
        index += 1;
    }
    for _ in 0..argc.max(0) {
        if index >= record.len() {
            break;
        }
        skip_string(&mut index);
    }
    let prefix = format!("{name}=");
    let prefix = prefix.as_bytes();
    while record.get(index).is_some_and(|byte| *byte != 0) {
        let start = index;
        while record.get(index).is_some_and(|byte| *byte != 0) {
            index += 1;
        }
        if let Some(entry) = record.get(start..index) {
            if entry.starts_with(prefix) {
                let value = String::from_utf8_lossy(entry.get(prefix.len()..).unwrap_or(&[]));
                return if value.is_empty() {
                    None
                } else {
                    Some(value.into_owned())
                };
            }
        }
        index += 1;
    }
    None
}

fn process_arguments(_pid: i32) -> Option<Vec<u8>> {
    // KERN_PROCARGS2 is macOS-only and not exposed by the platform interface.
    None
}

async fn run_process(
    ctx: &FetchContext<'_>,
    command: String,
    arguments: Vec<String>,
    timeout: Duration,
    ceiling: Option<usize>,
) -> Result<Vec<u8>, RunFailure> {
    let process = Command {
        command,
        arguments,
        stdin: None,
    };
    let result = if let Some(ceiling) = ceiling {
        let may_start = || true;
        ctx.env
            .processes
            .run_bounded(process, timeout, ceiling, &may_start)
            .await
    } else {
        ctx.env.processes.run(process, timeout).await
    };
    match result {
        Ok(output) if output.exit_code == 0 => Ok(output.stdout),
        Ok(_) => Err(RunFailure::Exited),
        Err(ProcessError::TimedOut) => Err(RunFailure::TimedOut),
        Err(ProcessError::Missing | ProcessError::Failed) => Err(RunFailure::CouldNotStart),
    }
}

/// The Windows host: see `CLI_STATUS_ARGUMENTS`.
fn windows(ctx: &FetchContext<'_>) -> bool {
    ctx.env.os_name == "Windows"
}

fn locate_cli(ctx: &FetchContext<'_>) -> Option<String> {
    let path = ctx.env.processes.find("agy")?;
    Some(
        path.file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| path.to_string_lossy().into_owned()),
    )
}

fn cli_answer(data: &[u8]) -> CliAnswer {
    let Ok(reply) = serde_json::from_slice::<CliReply>(data) else {
        return CliAnswer::Failed(Unavailability::UnreadableReply);
    };
    if reply.status.as_deref() != Some("SUCCESS") {
        return CliAnswer::Failed(Unavailability::UnreadableReply);
    }
    let Some(usage) = reply.command.and_then(|command| command.data) else {
        return CliAnswer::Failed(Unavailability::UnreadableReply);
    };
    let windows = windows_from_cli(&usage);
    if windows.is_empty() {
        CliAnswer::NoLimits
    } else {
        CliAnswer::Windows(windows)
    }
}

async fn ask_cli(ctx: &FetchContext<'_>, binary: &str, offline: bool) -> CliAnswer {
    if offline {
        return CliAnswer::Failed(Unavailability::Unreachable);
    }
    let (minimum, outdated, arguments): (_, _, &[&str]) = if windows(ctx) {
        (
            CLI_WINDOWS_VERSION,
            Unavailability::AntigravityCLIOutdatedOnWindows,
            &CLI_WINDOWS_ARGUMENTS,
        )
    } else {
        (
            CLI_MINIMUM_VERSION,
            Unavailability::AntigravityCLIOutdated,
            &CLI_ARGUMENTS,
        )
    };
    match run_process(
        ctx,
        binary.to_owned(),
        vec!["--version".into()],
        CLI_VERSION_DEADLINE,
        Some(CLI_VERSION_CEILING),
    )
    .await
    {
        Ok(printed) if at_least(&String::from_utf8_lossy(&printed), minimum) => {}
        Err(RunFailure::CouldNotStart) => {
            return CliAnswer::NotAsked(Unavailability::AntigravityCLIMissing);
        }
        _ => return CliAnswer::NotAsked(outdated),
    }
    if windows(ctx) {
        let status = CLI_STATUS_ARGUMENTS.map(str::to_owned).to_vec();
        match run_process(
            ctx,
            binary.to_owned(),
            status,
            CLI_DEADLINE,
            Some(CLI_VERSION_CEILING),
        )
        .await
        {
            Ok(_) => {}
            Err(RunFailure::CouldNotStart) => {
                return CliAnswer::NotAsked(Unavailability::AntigravityCLIMissing);
            }
            Err(RunFailure::TimedOut) => return CliAnswer::Failed(Unavailability::Unreachable),
            Err(RunFailure::Exited) => {
                return CliAnswer::NotAsked(Unavailability::NotSignedIn);
            }
        }
    }
    let arguments: Vec<String> = arguments.iter().map(|arg| (*arg).to_owned()).collect();
    match run_process(
        ctx,
        binary.to_owned(),
        arguments,
        CLI_DEADLINE,
        Some(CLI_OUTPUT_CEILING),
    )
    .await
    {
        Ok(data) => cli_answer(&data),
        Err(RunFailure::CouldNotStart) => {
            CliAnswer::NotAsked(Unavailability::AntigravityCLIMissing)
        }
        Err(RunFailure::TimedOut) => CliAnswer::Failed(Unavailability::Unreachable),
        Err(RunFailure::Exited) => CliAnswer::Failed(Unavailability::UnreadableReply),
    }
}

fn weigh(server: ProviderUsage, cli: CliAnswer, now: Instant) -> ProviderUsage {
    match cli {
        CliAnswer::Windows(windows) => {
            let mut usage = ProviderUsage::new(primary(), State::Live, Some(now));
            usage.windows = windows;
            recording(usage, UsageRoute::AntigravityCLI, &server.attempts)
        }
        CliAnswer::NoLimits => recording(
            unavailable(Unavailability::NoLimitsReported),
            UsageRoute::AntigravityCLI,
            &server.attempts,
        ),
        CliAnswer::Failed(reason) => {
            let mut result = server;
            result.attempts.push(Attempt {
                route: UsageRoute::AntigravityCLI,
                state: State::Unavailable { reason },
                discarded_for_account_mismatch: false,
            });
            result
        }
        CliAnswer::NotAsked(_) => server,
    }
}

fn cli_only(cli: CliAnswer, now: Instant) -> ProviderUsage {
    match &cli {
        CliAnswer::Windows(_) => weigh(unavailable(Unavailability::Loading), cli, now),
        CliAnswer::NoLimits => recording(
            unavailable(Unavailability::NoLimitsReported),
            UsageRoute::AntigravityCLI,
            &[],
        ),
        CliAnswer::Failed(reason) | CliAnswer::NotAsked(reason) => {
            recording(unavailable(*reason), UsageRoute::AntigravityCLI, &[])
        }
    }
}

async fn post(
    ctx: &FetchContext<'_>,
    method: &str,
    scheme: Scheme,
    port: i64,
    token: &str,
) -> Result<Vec<u8>, Failure> {
    let mut headers = BTreeMap::new();
    headers.insert("Content-Type".into(), "application/json".into());
    headers.insert(CSRF_HEADER.into(), token.to_owned());
    let request = Request {
        method: "POST".into(),
        url: format!("{}://127.0.0.1:{port}/{method}", scheme.as_str()),
        headers,
        body: Some(b"{}".to_vec()),
        timeout: Duration::from_secs(6),
    };
    match ctx.env.http.send(request).await {
        Ok(reply) => match reply.status {
            200 => Ok(reply.body),
            401 | 403 => Err(Failure::Refused),
            _ => Err(Failure::WrongPort),
        },
        Err(_) => Err(Failure::WrongPort),
    }
}

async fn ask(
    ctx: &FetchContext<'_>,
    scheme: Scheme,
    port: i64,
    token: &str,
) -> Result<Vec<UsageWindow>, Failure> {
    let data = match post(ctx, QUOTA_METHOD, scheme, port, token).await {
        Ok(data) => data,
        Err(failure) => return Err(failure),
    };
    let Ok(reply) = serde_json::from_slice::<Reply>(&data) else {
        return Err(Failure::Unreadable);
    };
    Ok(windows_from_reply(&reply))
}

async fn plan(ctx: &FetchContext<'_>, scheme: Scheme, port: i64, token: &str) -> Option<String> {
    match post(ctx, STATUS_METHOD, scheme, port, token).await {
        Ok(data) => plan_from(&data),
        Err(_) => None,
    }
}

async fn language_server_processes(ctx: &FetchContext<'_>) -> Vec<(i32, String)> {
    let arguments = vec![
        "-axww".to_owned(),
        "-o".to_owned(),
        "pid=,command=".to_owned(),
    ];
    let Some(listing) = run_process(ctx, "ps".into(), arguments, Duration::MAX, None)
        .await
        .ok()
        .and_then(|data| String::from_utf8(data).ok())
    else {
        return vec![];
    };
    let lines: Vec<&str> = listing
        .split('\n')
        .filter(|line| line.contains("/language_server"))
        .collect();
    let mut processes = vec![];
    for origin in ["/Antigravity.app/", "/Antigravity IDE.app/"] {
        for line in lines.iter().copied().filter(|line| line.contains(origin)) {
            let fields: Vec<&str> = line.split(' ').filter(|field| !field.is_empty()).collect();
            let Some(pid) = fields.first().and_then(|field| field.parse::<i32>().ok()) else {
                continue;
            };
            if let Some(flag) = fields.iter().position(|field| *field == "--csrf_token") {
                if let Some(token) = fields.get(flag + 1) {
                    processes.push((pid, (*token).to_owned()));
                    continue;
                }
            }
            if let Some(record) = process_arguments(pid) {
                if let Some(token) = environment_value(ENVIRONMENT_TOKEN, &record) {
                    processes.push((pid, token));
                }
            }
        }
    }
    processes
}

async fn listening_ports(ctx: &FetchContext<'_>, pid: i32) -> Vec<i64> {
    let arguments = vec![
        "-nP".into(),
        "-a".into(),
        "-p".into(),
        pid.to_string(),
        "-iTCP".into(),
        "-sTCP:LISTEN".into(),
        "-F".into(),
        "n".into(),
    ];
    let Some(listing) = run_process(ctx, "lsof".into(), arguments, Duration::MAX, None)
        .await
        .ok()
        .and_then(|data| String::from_utf8(data).ok())
    else {
        return vec![];
    };
    listing
        .split('\n')
        .filter_map(|line| {
            if !line.starts_with('n') {
                return None;
            }
            line.split(':')
                .rfind(|part| !part.is_empty())
                .and_then(|port| port.parse::<i64>().ok())
        })
        .collect()
}

/// The servers to ask, and whether Antigravity runs one that cannot be asked.
async fn locate_servers(ctx: &FetchContext<'_>) -> (Vec<Server>, bool) {
    let mut servers = vec![];
    // Where the system lists them itself, on Windows, there is no `ps`.
    let listed = ctx
        .env
        .processes
        .local_servers(antigravity_servers::PROGRAM)
        .await;
    if let Some(listed) = listed {
        let found = antigravity_servers::among(&listed, |program| {
            antigravity_servers::published(ctx.env.files.as_ref(), ctx.env.paths.home(), program)
        });
        servers.extend(found.servers.into_iter().map(|(ports, token)| Server {
            ports: ports.into_iter().map(i64::from).collect(),
            token,
        }));
        return (servers, found.withholds_token);
    }
    for (pid, token) in language_server_processes(ctx).await {
        let ports = listening_ports(ctx, pid).await;
        if !ports.is_empty() {
            servers.push(Server { ports, token });
        }
    }
    (servers, false)
}

async fn language_server(ctx: &FetchContext<'_>) -> ProviderUsage {
    let (servers, withheld) = locate_servers(ctx).await;
    let mut answered_empty = false;
    // One that keeps its token to itself is running all the same.
    let mut something_answered = withheld;
    for server in servers {
        for port in server.ports {
            for scheme in [Scheme::Https, Scheme::Http] {
                match ask(ctx, scheme, port, &server.token).await {
                    Ok(windows) if !windows.is_empty() => {
                        let plan = plan(ctx, scheme, port, &server.token).await;
                        let mut usage =
                            ProviderUsage::new(primary(), State::Live, Some(ctx.env.clock.now()));
                        usage.windows = windows;
                        usage.plan = plan;
                        return usage;
                    }
                    Ok(_) => {
                        answered_empty = true;
                        something_answered = true;
                    }
                    Err(Failure::WrongPort) => {}
                    Err(Failure::Refused | Failure::Unreadable) => {
                        something_answered = true;
                    }
                }
            }
        }
    }
    if answered_empty {
        return unavailable(Unavailability::NoLimitsReported);
    }
    unavailable(if something_answered {
        Unavailability::AntigravityNotAnswering
    } else {
        Unavailability::AntigravityNotRunning
    })
}

#[async_trait]
impl UsageProvider for Antigravity {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let now = ctx.env.clock.now();
        match ctx.source {
            UsageSource::DesktopApp => {
                recording(language_server(&ctx).await, UsageRoute::LanguageServer, &[])
            }
            UsageSource::Tooling => match locate_cli(&ctx) {
                None => recording(
                    unavailable(Unavailability::AntigravityCLIMissing),
                    UsageRoute::AntigravityCLI,
                    &[],
                ),
                Some(binary) => cli_only(
                    ask_cli(&ctx, &binary, ctx.env.processes.network_offline()).await,
                    now,
                ),
            },
            _ => {
                let server =
                    recording(language_server(&ctx).await, UsageRoute::LanguageServer, &[]);
                // On Windows the CLI is asked only when it is the source
                // chosen: its guard has not been tried on a real PC.
                if !server.reports_something() && !windows(&ctx) {
                    if let Some(binary) = locate_cli(&ctx) {
                        let cli = ask_cli(&ctx, &binary, ctx.env.processes.network_offline()).await;
                        return weigh(server, cli, now);
                    }
                }
                server
            }
        }
    }
}

#[cfg(test)]
#[path = "antigravity_windows_tests.rs"]
mod windows_tests;

#[cfg(test)]
mod tests {
    use super::*;

    // AntigravityParsingTests.capturedReply, scopes, remainingIsInverted, resetTimes
    #[test]
    fn parses_captured_quota() {
        let reply: Reply = serde_json::from_str(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/antigravity-quota.json"
        ))
        .unwrap();
        let windows = windows_from_reply(&reply);
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            ["gemini-5h", "gemini-weekly", "3p-5h", "3p-weekly"]
        );
        assert_eq!(
            windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [Kind::FiveHour, Kind::Weekly, Kind::FiveHour, Kind::Weekly]
        );
        assert_eq!(
            windows
                .iter()
                .map(|w| w.scope.as_deref())
                .collect::<Vec<_>>(),
            [
                Some("Gemini"),
                Some("Gemini"),
                Some("Claude and GPT"),
                Some("Claude and GPT")
            ]
        );
        let weekly = &windows[1];
        assert!((weekly.used_fraction - 0.0050932).abs() < 0.000_001);
        assert!(!weekly.is_exhausted);
        assert_eq!(
            weekly.resets_at,
            Some(
                DateTime::parse_from_rfc3339("2026-09-11T06:11:46Z")
                    .unwrap()
                    .with_timezone(&Utc)
            )
        );
        let untouched = &windows[3];
        assert_eq!(untouched.used_fraction, 0.0);
    }

    // AntigravityParsingTests.exhausted, unreadableWindowIsDropped, numberedWindows, emptyReply
    #[test]
    fn filters_and_names_windows() {
        let decode = |json: &str| -> Vec<UsageWindow> {
            let reply: Reply = serde_json::from_str(json).unwrap();
            windows_from_reply(&reply)
        };
        let exhausted = decode(
            r#"{"response":{"groups":[{"displayName":"Gemini Models","buckets":[{"bucketId":"gemini-5h","window":"5h","remainingFraction":0}]}]}}"#,
        );
        let first = exhausted.first().unwrap();
        assert!(first.is_exhausted);
        assert_eq!(first.percent_value(false), 100);

        let filtered = decode(
            r#"{"response":{"groups":[{"displayName":"Gemini Models","buckets":[{"bucketId":"mystery","window":"fortnightly","remainingFraction":0.5},{"bucketId":"nameless","remainingFraction":0.5},{"bucketId":"gemini-5h","window":"5h","remainingFraction":0.5}]}]}}"#,
        );
        assert_eq!(
            filtered.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            ["gemini-5h"]
        );

        let numbered = decode(
            r#"{"response":{"groups":[{"displayName":"Gemini Models","buckets":[{"bucketId":"a","window":"3h","remainingFraction":1},{"bucketId":"b","window":"7d","remainingFraction":1},{"bucketId":"c","window":"30d","remainingFraction":1}]}]}}"#,
        );
        assert_eq!(
            numbered.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        assert_eq!(
            numbered.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [
                Kind::Other { seconds: 3 * 3_600 },
                Kind::Weekly,
                Kind::Other {
                    seconds: 30 * 86_400
                }
            ]
        );
        assert!(decode("{}").is_empty());
        assert!(decode(r#"{"response":{"groups":[]}}"#).is_empty());
    }

    // AntigravityParsingTests.tokenFromEnvironment
    #[test]
    fn token_from_environment() {
        fn build_record(arguments: &[&str], environment: &[&str]) -> Vec<u8> {
            let mut bytes = (arguments.len() as i32).to_le_bytes().to_vec();
            bytes.extend_from_slice(
                b"/Applications/Antigravity.app/Contents/Resources/bin/language_server",
            );
            bytes.extend_from_slice(&[0, 0, 0]);
            for string in arguments.iter().chain(environment) {
                bytes.extend_from_slice(string.as_bytes());
                bytes.push(0);
            }
            bytes.push(0);
            bytes.extend_from_slice(b"executable_path=/x");
            bytes.push(0);
            bytes
        }
        let record = build_record(
            &[
                "language_server",
                "--standalone",
                "ANTIGRAVITY_SERVER_CSRF_TOKEN=not-this",
                "--enable_sidecars",
            ],
            &[
                "HOME=/Users/someone",
                "ANTIGRAVITY_SERVER_CSRF_TOKEN=abc-123",
                "PATH=/usr/bin",
            ],
        );
        assert_eq!(
            environment_value("ANTIGRAVITY_SERVER_CSRF_TOKEN", &record).as_deref(),
            Some("abc-123")
        );
        assert_eq!(environment_value("ANTIGRAVITY_SERVER", &record), None);

        let empty = build_record(&["language_server"], &["ANTIGRAVITY_SERVER_CSRF_TOKEN="]);
        assert_eq!(
            environment_value("ANTIGRAVITY_SERVER_CSRF_TOKEN", &empty),
            None
        );
        assert_eq!(
            environment_value("ANTIGRAVITY_SERVER_CSRF_TOKEN", &[]),
            None
        );
    }

    // AntigravityParsingTests.planName
    #[test]
    fn plan_name_mapping() {
        let plan = |json: &str| plan_from(json.as_bytes());
        assert_eq!(
            plan(r#"{"userStatus":{"planStatus":{"planInfo":{"teamsTier":"TEAMS_TIER_PRO","planName":"Pro"}},"userTier":{"id":"g1-ultra-lite-tier","name":"Google AI Ultra"}}}"#).as_deref(),
            Some("Ultra")
        );
        assert_eq!(
            plan(r#"{"userStatus":{"planStatus":{"planInfo":{"planName":"Pro"}},"userTier":{"id":"","name":""}}}"#).as_deref(),
            Some("Pro")
        );
        assert_eq!(
            plan(r#"{"userStatus":{"planStatus":{"planInfo":{"planName":"Pro"}}}}"#).as_deref(),
            Some("Pro")
        );
        assert_eq!(
            plan(r#"{"userStatus":{"userTier":{"name":"Antigravity Starter"}}}"#).as_deref(),
            Some("Antigravity Starter")
        );
        assert_eq!(plan(r#"{"userStatus":{}}"#), None);
        assert_eq!(plan("not json"), None);
    }

    // AntigravityCLITests.capturedReply, argonGroup, remainingIsInverted, resetTimes,
    // sameMappingAsTheLanguageServer, exhausted, noLimits, unreadable
    #[test]
    fn cli_answers() {
        let cli_windows = |data: &str| -> Option<Vec<UsageWindow>> {
            match cli_answer(data.as_bytes()) {
                CliAnswer::Windows(windows) => Some(windows),
                _ => None,
            }
        };
        let captured = cli_windows(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/antigravity-cli-usage.json"
        ))
        .unwrap();
        assert_eq!(
            captured.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            ["gemini-5h", "gemini-weekly", "3p-5h", "3p-weekly"]
        );
        assert_eq!(
            captured
                .iter()
                .map(|w| w.scope.as_deref())
                .collect::<Vec<_>>(),
            [
                Some("Gemini"),
                Some("Gemini"),
                Some("Claude and GPT"),
                Some("Claude and GPT")
            ]
        );
        assert!((captured[0].used_fraction - 0.6).abs() < 0.000_001);
        assert!((captured[1].used_fraction - 0.25).abs() < 0.000_001);
        assert_eq!(captured[3].used_fraction, 0.0);
        assert!(!captured[3].is_exhausted);
        assert_eq!(
            captured[1].resets_at,
            Some(
                DateTime::parse_from_rfc3339("2026-10-18T10:19:51Z")
                    .unwrap()
                    .with_timezone(&Utc)
            )
        );

        let server: Reply = serde_json::from_str(
            r#"{"response":{"groups":[
              {"displayName":"Gemini Models","buckets":[
                {"bucketId":"gemini-weekly","window":"weekly","remainingFraction":0.75,"resetTime":"2026-10-18T10:19:51Z"},
                {"bucketId":"gemini-5h","window":"5h","remainingFraction":0.4,"resetTime":"2026-10-14T11:34:51Z"}]},
              {"displayName":"Claude and GPT models","buckets":[
                {"bucketId":"3p-weekly","window":"weekly","remainingFraction":1,"resetTime":"2026-10-21T06:34:51Z"},
                {"bucketId":"3p-5h","window":"5h","remainingFraction":1,"resetTime":"2026-10-14T11:34:51Z"}]}
            ]}}"#,
        )
        .unwrap();
        assert!(windows_from_reply(&server) == captured);

        let argon = cli_windows(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/antigravity-cli-usage-argon.json"
        ))
        .unwrap();
        let argon_window = argon
            .iter()
            .find(|window| window.id == "gemini-argon-wtu-weekly")
            .unwrap();
        assert_eq!(argon_window.kind, Kind::Weekly);
        assert_eq!(argon_window.scope.as_deref(), Some("Gemini 4 Argon"));
        assert!((argon_window.used_fraction - 0.6).abs() < 1e-9);
        assert_eq!(
            argon
                .iter()
                .filter_map(|w| w.scope.as_deref())
                .collect::<std::collections::BTreeSet<_>>(),
            ["Gemini", "Claude and GPT", "Gemini 4 Argon"]
                .into_iter()
                .collect()
        );

        let exhausted = cli_windows(
            r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":0}]}]}}}"#,
        )
        .unwrap();
        assert!(exhausted[0].is_exhausted);
        assert_eq!(exhausted[0].percent_value(false), 100);

        for no_limits in [
            r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[]}}}"#,
            r#"{"status":"SUCCESS","command":{"name":"usage","data":{}}}"#,
        ] {
            assert!(matches!(
                cli_answer(no_limits.as_bytes()),
                CliAnswer::NoLimits
            ));
        }
        for body in [
            r#"{"conversation_id":"","status":"ERROR","response":"","error":"Eligibility check failed","num_turns":0}"#,
            r#"{"conversation_id":"abc","status":"SUCCESS","response":"Your usage is fine.","num_turns":1}"#,
            "",
            "not json",
        ] {
            assert!(matches!(
                cli_answer(body.as_bytes()),
                CliAnswer::Failed(Unavailability::UnreadableReply)
            ));
        }
    }

    // AntigravityCLITests.versionGate, arguments
    #[test]
    fn version_gate_and_arguments() {
        for version in [
            "1.3.5\n",
            "1.1.11",
            "1.1.12",
            "1.2.0",
            "2.0",
            "1.2.0-beta",
            "10.0.0",
        ] {
            assert!(at_least(version, CLI_MINIMUM_VERSION), "{version}");
        }
        for version in [
            "1.1.10",
            "1.1.3",
            "1.0.16",
            "0.9.0",
            "",
            "agy version 1.3.5",
            "1",
            "unknown",
        ] {
            assert!(!at_least(version, CLI_MINIMUM_VERSION), "{version}");
        }
        assert_eq!(
            CLI_ARGUMENTS,
            [
                "--log-file",
                "/dev/null",
                "-p",
                "/usage",
                "--output-format",
                "json"
            ]
        );
    }

    // AntigravityCLITests.openerLeadsPath
    #[test]
    fn opener_leads_path() {
        let inherited = BTreeMap::from([
            ("PATH".into(), "/usr/bin:/bin".into()),
            ("HOME".into(), "/Users/me".into()),
        ]);
        let environment = cli_environment(
            "/Users/me/.local/bin/agy",
            &inherited,
            Some("/tmp/Pulse-agy-opener"),
        );
        assert_eq!(
            environment.get("PATH").map(String::as_str),
            Some("/tmp/Pulse-agy-opener:/Users/me/.local/bin:/usr/bin:/bin")
        );
        assert_eq!(
            environment.get("HOME").map(String::as_str),
            Some("/Users/me")
        );
        let without = cli_environment(
            "/Users/me/.local/bin/agy",
            &BTreeMap::from([("PATH".into(), "/usr/bin:/bin".into())]),
            None,
        );
        assert_eq!(
            without.get("PATH").map(String::as_str),
            Some("/Users/me/.local/bin:/usr/bin:/bin")
        );
    }

    // AntigravityCLITests.offlineIsNotAsked
    #[tokio::test]
    async fn offline_is_not_asked() {
        let env = pulse_platform::replay::offline(
            std::path::PathBuf::from("/home/user"),
            Instant::UNIX_EPOCH,
        );
        let settings = crate::ProviderSettings::new();
        let ctx = FetchContext {
            account: primary(),
            credential: None,
            server_address: None,
            site: None,
            source: UsageSource::Automatic,
            settings: &settings,
            env: &env,
        };
        assert!(matches!(
            ask_cli(&ctx, "/nonexistent/agy", true).await,
            CliAnswer::Failed(Unavailability::Unreachable)
        ));
        assert!(matches!(
            ask_cli(&ctx, "/nonexistent/agy", false).await,
            CliAnswer::NotAsked(Unavailability::AntigravityCLIMissing)
        ));
    }
}

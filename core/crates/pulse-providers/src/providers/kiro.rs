use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use pulse_model::{
    AccountKey, Attempt, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageRoute, UsageSource, UsageWindow,
};
use pulse_platform::{Command, ProcessError, ProcessSession, Request};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::Duration;

pub struct Kiro;

static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Kiro,
    display_name: "Kiro",
    billing: Billing::Subscription,
    icon_resource: "kiro",
    credential: Credential::LocalLogin,
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "kiro",
    discovery_paths: &[
        ".kiro",
        "Library/Application Support/kiro-cli",
        "/Applications/Kiro.app",
        "Applications/Kiro.app",
        "/Applications/Kiro CLI.app",
        "Applications/Kiro CLI.app",
    ],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const SERVICE: &str = "https://codewhisperer.us-east-1.amazonaws.com/";
const ACP_ARGUMENTS: [&str; 5] = ["acp", "--agent-engine", "v3", "--auth-method", "cli"];
const ACP_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Deserialize)]
struct ResultReply {
    success: bool,
    message: Option<String>,
    data: Option<Payload>,
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "planName")]
    plan_name: Option<String>,
    #[serde(rename = "billingCycleReset")]
    billing_cycle_reset: Option<String>,
    #[serde(rename = "usageBreakdowns")]
    usage_breakdowns: Vec<Breakdown>,
}

#[derive(Deserialize)]
struct Breakdown {
    #[serde(rename = "resourceType")]
    resource_type: Option<String>,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    used: Option<f64>,
    limit: Option<f64>,
    percentage: Option<f64>,
    #[serde(rename = "hasLimit")]
    has_limit: Option<bool>,
}

enum AcpFailure {
    ExecutableNotFound,
    Offline,
    StartFailed,
    TimedOut,
    Closed,
    Server(String),
}

fn primary() -> AccountKey {
    AccountKey::primary(ProviderId::Kiro)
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

fn is_swift_whitespace_or_newline(c: char) -> bool {
    c == '\t'
        || matches!(
            c as u32,
            0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
        )
        || matches!(c as u32, 0x0A..=0x0D | 0x85 | 0x2028 | 0x2029)
}

fn stable_id_component(value: Option<&str>) -> Option<String> {
    let value = value?;
    let trimmed = value.trim_matches(is_swift_whitespace_or_newline);
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_lowercase())
    }
}

fn parse_date(text: &str) -> Option<Instant> {
    let trimmed = text.trim_matches(is_swift_whitespace_or_newline);
    let mut parts = trimmed.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Foundation's DateFormatter normalizes an overflowing day such as Feb 30.
    let first = NaiveDate::from_ymd_opt(year, month, 1)?;
    let date = first.checked_add_days(chrono::Days::new((day - 1) as u64))?;
    let midnight = date.and_hms_opt(0, 0, 0)?;
    Some(DateTime::from_naive_utc_and_offset(midnight, Utc))
}

fn windows_from_payload(payload: &Payload) -> Vec<UsageWindow> {
    let reset = payload.billing_cycle_reset.as_deref().and_then(parse_date);
    let mut occurrences: BTreeMap<String, usize> = BTreeMap::new();
    let mut windows = vec![];
    for item in &payload.usage_breakdowns {
        if item.has_limit == Some(false) {
            continue;
        }
        let Some(limit) = item.limit else {
            continue;
        };
        if !limit.is_finite() || limit <= 0.0 {
            continue;
        }
        let used = if let Some(reported) = item.used.filter(|value| value.is_finite()) {
            reported
        } else if let Some(percent) = item.percentage.filter(|value| value.is_finite()) {
            percent / 100.0 * limit
        } else {
            continue;
        };
        let resource = stable_id_component(item.resource_type.as_deref())
            .or_else(|| stable_id_component(item.display_name.as_deref()))
            .unwrap_or_else(|| "usage".into());
        let occurrence = occurrences.get(&resource).copied().unwrap_or(0);
        occurrences.insert(resource.clone(), occurrence + 1);
        let id = if occurrence == 0 {
            resource
        } else {
            format!("{resource}.{}", occurrence + 1)
        };
        let mut window = UsageWindow::new(
            id,
            Kind::Monthly,
            (used / limit).clamp(0.0, 1.0),
            30 * 86_400,
            reset,
        );
        window.scope = item
            .display_name
            .clone()
            .or_else(|| item.resource_type.clone());
        window.reports_length = false;
        window.is_exhausted = used >= limit;
        windows.push(window);
    }
    windows
}

fn reason_for_message(message: Option<&str>) -> Unavailability {
    let text = message.unwrap_or("").to_lowercase();
    if text.contains("sign in") || text.contains("not authenticated") || text.contains("login") {
        return Unavailability::KiroSignInRequired;
    }
    if text.contains("method not found")
        || text.contains("unsupported")
        || text.contains("agent-engine")
    {
        return Unavailability::KiroVersionUnsupported;
    }
    Unavailability::UnreadableReply
}

fn reason_for_failure(failure: &AcpFailure) -> Unavailability {
    match failure {
        AcpFailure::ExecutableNotFound => Unavailability::KiroNotInstalled,
        AcpFailure::Server(message) => reason_for_message(Some(message)),
        AcpFailure::Offline
        | AcpFailure::StartFailed
        | AcpFailure::TimedOut
        | AcpFailure::Closed => Unavailability::Unreachable,
    }
}

fn process_failure(error: ProcessError) -> AcpFailure {
    match error {
        ProcessError::TimedOut => AcpFailure::TimedOut,
        ProcessError::Missing | ProcessError::Failed => AcpFailure::Closed,
    }
}

async fn send_request(
    session: &mut Box<dyn ProcessSession>,
    id: i64,
    method: &str,
    params: Value,
) -> Result<Vec<u8>, AcpFailure> {
    let message = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    });
    let mut bytes = match serde_json::to_vec(&message) {
        Ok(bytes) => bytes,
        Err(_) => return Err(AcpFailure::StartFailed),
    };
    bytes.push(b'\n');
    session.write(&bytes).await.map_err(process_failure)?;
    loop {
        match session.read_line(ACP_TIMEOUT).await {
            Ok(Some(line)) => {
                if line.is_empty() {
                    continue;
                }
                let Ok(value) = serde_json::from_slice::<Value>(&line) else {
                    continue;
                };
                let Some(object) = value.as_object() else {
                    continue;
                };
                if object.get("id").and_then(Value::as_i64) != Some(id) {
                    continue;
                }
                if let Some(error) = object.get("error").and_then(Value::as_object) {
                    let reason = error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_owned();
                    return Err(AcpFailure::Server(reason));
                }
                let result = object
                    .get("result")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                let data = match serde_json::to_vec(&Value::Object(result)) {
                    Ok(data) => data,
                    Err(_) => b"{}".to_vec(),
                };
                return Ok(data);
            }
            Ok(None) => {
                let _ = session.exit_code();
                return Err(AcpFailure::Closed);
            }
            Err(error) => return Err(process_failure(error)),
        }
    }
}

/// Kiro CLI with no way to its service takes itself for signed out and opens a
/// sign-in page, at every refresh (steipete/CodexBar#4589). So it is started
/// only when the service answers, whatever it answers. Nothing is sent but the
/// address. The Mac app does not ask first.
async fn service_answers(ctx: &FetchContext<'_>) -> bool {
    let mut request = Request::get(SERVICE);
    request.method = "HEAD".into();
    request.timeout = Duration::from_secs(4);
    ctx.env.http.send(request).await.is_ok()
}

async fn acp_usage(ctx: &FetchContext<'_>) -> Result<Vec<u8>, AcpFailure> {
    if ctx.env.processes.find("kiro-cli").is_none() {
        return Err(AcpFailure::ExecutableNotFound);
    }
    if ctx.env.os_name == "Windows" && !service_answers(ctx).await {
        return Err(AcpFailure::Offline);
    }
    let command = Command {
        command: "kiro-cli".into(),
        arguments: ACP_ARGUMENTS.iter().map(|arg| (*arg).to_owned()).collect(),
        stdin: None,
    };
    let mut session = ctx
        .env
        .processes
        .start(command)
        .await
        .map_err(process_failure)?;
    let _ = send_request(
        &mut session,
        1,
        "initialize",
        json!({
            "protocolVersion": 1,
            "clientCapabilities": {},
            "clientInfo": {"name": "Pulse", "version": "0.1"},
        }),
    )
    .await?;
    send_request(&mut session, 2, "_kiro/account/getUsage", json!({})).await
}

fn failure_usage(failure: &AcpFailure) -> ProviderUsage {
    recording(
        unavailable(reason_for_failure(failure)),
        UsageRoute::KiroACP,
        &[],
    )
}

#[async_trait]
impl UsageProvider for Kiro {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let data = match acp_usage(&ctx).await {
            Ok(data) => data,
            Err(failure) => return failure_usage(&failure),
        };
        let Ok(result) = serde_json::from_slice::<ResultReply>(&data) else {
            return recording(
                unavailable(Unavailability::UnreadableReply),
                UsageRoute::KiroACP,
                &[],
            );
        };
        if !result.success {
            return recording(
                unavailable(reason_for_message(result.message.as_deref())),
                UsageRoute::KiroACP,
                &[],
            );
        }
        let Some(payload) = result.data else {
            return recording(
                unavailable(Unavailability::NoLimitsReported),
                UsageRoute::KiroACP,
                &[],
            );
        };
        let windows = windows_from_payload(&payload);
        if windows.is_empty() {
            return recording(
                unavailable(Unavailability::NoLimitsReported),
                UsageRoute::KiroACP,
                &[],
            );
        }
        let mut usage = ProviderUsage::new(primary(), State::Live, Some(ctx.env.clock.now()));
        usage.windows = windows;
        usage.plan = payload.plan_name.clone();
        recording(usage, UsageRoute::KiroACP, &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::UsageSource;
    use pulse_platform::{Output, Processes, Response, replay::ReplayHttp};
    use std::{
        path::PathBuf,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    /// Kiro CLI, which counts how often it is started and never answers.
    #[derive(Default)]
    struct Cli(AtomicUsize);

    #[async_trait]
    impl Processes for Cli {
        fn find(&self, command: &str) -> Option<PathBuf> {
            Some(command.into())
        }
        async fn run(&self, _: Command, _: Duration) -> Result<Output, ProcessError> {
            Err(ProcessError::Failed)
        }
        async fn start(&self, _: Command) -> Result<Box<dyn ProcessSession>, ProcessError> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Err(ProcessError::Failed)
        }
    }

    #[tokio::test]
    async fn the_cli_is_not_started_on_windows_without_a_connection() {
        let refused = || {
            Ok(Response {
                status: 403,
                headers: Default::default(),
                body: Vec::new(),
            })
        };
        for (os_name, answer, started) in [
            ("Windows", Err(Unavailability::Unreachable), 0),
            ("Windows", refused(), 1),
            ("macOS", Err(Unavailability::Unreachable), 1),
        ] {
            let mut asked = Request::get(SERVICE);
            asked.method = "HEAD".into();
            asked.timeout = Duration::from_secs(4);
            let cli = Arc::new(Cli::default());
            let mut env = pulse_platform::replay::offline("/home/user".into(), Utc::now());
            env.os_name = os_name;
            env.processes = cli.clone();
            env.http = Arc::new(ReplayHttp::new(vec![(asked, answer)]));
            let settings = Default::default();
            let usage = Kiro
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
            let reason = Unavailability::Unreachable;
            assert!(usage.state == State::Unavailable { reason });
            assert_eq!(cli.0.load(Ordering::Relaxed), started);
        }
    }

    // KiroUsageTests.parsesUsage, parsesUsage's reset date, hasBundledIcon
    #[test]
    fn parses_usage_fixture() {
        let result: ResultReply = serde_json::from_str(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/kiro-pro-plus-usage.json"
        ))
        .unwrap();
        let payload = result.data.unwrap();
        assert!(result.success);
        assert_eq!(payload.plan_name.as_deref(), Some("KIRO PRO+"));
        let windows = windows_from_payload(&payload);
        assert_eq!(windows.len(), 2);
        assert_eq!(
            windows
                .iter()
                .map(|window| window.id.as_str())
                .collect::<Vec<_>>(),
            ["credit", "bonus_credit"]
        );
        assert_eq!(
            windows
                .iter()
                .map(|window| window.scope.as_deref())
                .collect::<Vec<_>>(),
            [Some("Credits"), Some("Bonus credits")]
        );
        assert!((windows[0].used_fraction - 0.061725).abs() < 0.000_001);
        assert_eq!(windows[1].used_fraction, 0.25);
        assert!(
            windows
                .iter()
                .all(|window| window.kind == Kind::Monthly && !window.reports_length)
        );
        assert!(windows.iter().all(|window| window.resets_at.is_some()));
        assert_eq!(META.icon_resource, "kiro");
    }

    // KiroUsageTests.rejectsInvalidLimits
    #[test]
    fn rejects_invalid_limits() {
        let payload = Payload {
            plan_name: Some("test".into()),
            billing_cycle_reset: Some("not-a-date".into()),
            usage_breakdowns: vec![
                Breakdown {
                    resource_type: Some("ZERO".into()),
                    display_name: None,
                    used: Some(1.0),
                    limit: Some(0.0),
                    percentage: None,
                    has_limit: Some(true),
                },
                Breakdown {
                    resource_type: Some("UNBOUNDED".into()),
                    display_name: None,
                    used: Some(1.0),
                    limit: Some(10.0),
                    percentage: None,
                    has_limit: Some(false),
                },
                Breakdown {
                    resource_type: Some("PERCENT".into()),
                    display_name: Some("Percent only".into()),
                    used: None,
                    limit: Some(80.0),
                    percentage: Some(12.5),
                    has_limit: Some(true),
                },
            ],
        };
        let windows = windows_from_payload(&payload);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].used_fraction, 0.125);
        assert_eq!(windows[0].resets_at, None);
    }

    // KiroUsageTests.stableWindowIDs
    #[test]
    fn stable_window_ids() {
        let result: ResultReply = serde_json::from_str(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/kiro-pro-plus-usage.json"
        ))
        .unwrap();
        let payload = result.data.unwrap();
        let original: BTreeMap<String, String> = windows_from_payload(&payload)
            .into_iter()
            .filter_map(|window| window.scope.map(|scope| (scope, window.id)))
            .collect();
        let reversed = Payload {
            plan_name: payload.plan_name.clone(),
            billing_cycle_reset: payload.billing_cycle_reset.clone(),
            usage_breakdowns: payload.usage_breakdowns.into_iter().rev().collect(),
        };
        let reordered: BTreeMap<String, String> = windows_from_payload(&reversed)
            .into_iter()
            .filter_map(|window| window.scope.map(|scope| (scope, window.id)))
            .collect();
        assert_eq!(reordered, original);
    }

    #[test]
    fn duplicate_ids_and_fallbacks() {
        let payload = Payload {
            plan_name: None,
            billing_cycle_reset: None,
            usage_breakdowns: vec![
                Breakdown {
                    resource_type: Some("CREDIT".into()),
                    display_name: Some("Credits".into()),
                    used: Some(1.0),
                    limit: Some(10.0),
                    percentage: None,
                    has_limit: None,
                },
                Breakdown {
                    resource_type: Some("credit".into()),
                    display_name: Some("Second credits".into()),
                    used: Some(2.0),
                    limit: Some(10.0),
                    percentage: None,
                    has_limit: Some(true),
                },
                Breakdown {
                    resource_type: None,
                    display_name: Some(" Display Name ".into()),
                    used: Some(5.0),
                    limit: Some(10.0),
                    percentage: None,
                    has_limit: Some(true),
                },
                Breakdown {
                    resource_type: None,
                    display_name: None,
                    used: Some(5.0),
                    limit: Some(10.0),
                    percentage: None,
                    has_limit: Some(true),
                },
                Breakdown {
                    resource_type: Some("   ".into()),
                    display_name: Some("".into()),
                    used: Some(1.0),
                    limit: Some(5.0),
                    percentage: None,
                    has_limit: Some(true),
                },
            ],
        };
        let windows = windows_from_payload(&payload);
        assert_eq!(
            windows
                .iter()
                .map(|window| window.id.as_str())
                .collect::<Vec<_>>(),
            ["credit", "credit.2", "display name", "usage", "usage.2"]
        );
        assert_eq!(
            windows
                .iter()
                .map(|window| window.scope.as_deref())
                .collect::<Vec<_>>(),
            [
                Some("Credits"),
                Some("Second credits"),
                Some(" Display Name "),
                None,
                Some("")
            ]
        );
    }

    // KiroUsageTests.classifiesFailures
    #[test]
    fn classifies_failures() {
        assert_eq!(
            reason_for_failure(&AcpFailure::ExecutableNotFound),
            Unavailability::KiroNotInstalled
        );
        assert_eq!(
            reason_for_failure(&AcpFailure::Server("Method not found".into())),
            Unavailability::KiroVersionUnsupported
        );
        assert_eq!(
            reason_for_message(Some("Please sign in")),
            Unavailability::KiroSignInRequired
        );
        assert_eq!(
            reason_for_failure(&AcpFailure::TimedOut),
            Unavailability::Unreachable
        );
        assert_eq!(
            reason_for_message(Some("not authenticated")),
            Unavailability::KiroSignInRequired
        );
        assert_eq!(
            reason_for_message(Some("login required")),
            Unavailability::KiroSignInRequired
        );
        assert_eq!(
            reason_for_message(Some("unsupported")),
            Unavailability::KiroVersionUnsupported
        );
        assert_eq!(
            reason_for_message(Some("agent-engine missing")),
            Unavailability::KiroVersionUnsupported
        );
        assert_eq!(
            reason_for_message(Some("something else")),
            Unavailability::UnreadableReply
        );
        assert_eq!(reason_for_message(None), Unavailability::UnreadableReply);
    }
}

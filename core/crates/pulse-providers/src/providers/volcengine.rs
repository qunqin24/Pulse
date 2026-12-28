use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use pulse_model::{
    Attempt, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageRoute,
    UsageSource, UsageWindow,
};
use pulse_platform::{Command, Headers, ProcessError, Request};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;
use url::Url;

pub struct Volcengine;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Volcengine,
    display_name: "Volcengine",
    billing: Billing::Subscription,
    icon_resource: "volcengine",
    credential: Credential::ApiKey { optional: true },
    brand_colour: Some(0x1664FF),
    routes: &[
        UsageSource::Automatic,
        UsageSource::Endpoint,
        UsageSource::Tooling,
    ],
    sites: &[],
    setup_slug: "volcengine",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const CODING_PLAN_URL: &str =
    "https://open.volcengineapi.com/?Action=GetCodingPlanUsage&Version=2024-01-01";
const AGENT_PLAN_URL: &str =
    "https://open.volcengineapi.com/?Action=GetAFPUsage&Version=2024-01-01";
const CONTENT_TYPE: &str = "application/x-www-form-urlencoded; charset=utf-8";
const ALGORITHM: &str = "HMAC-SHA256";
const SERVICE: &str = "ark";
const TERMINATOR: &str = "request";
const SIGNED_HEADERS: &str = "content-type;host;x-content-sha256;x-date";

struct Credentials {
    access_key_id: String,
    secret_access_key: String,
    region: String,
}

fn is_swift_whitespace(c: char) -> bool {
    c.is_whitespace()
        && !matches!(
            c,
            '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
        )
}

fn credentials_from(entered: Option<&str>) -> Option<Credentials> {
    let entered = entered?.trim();
    if entered.is_empty() {
        return None;
    }
    let (id, secret) = entered.split_once(':')?;
    let id = id.trim_matches(is_swift_whitespace);
    let secret = secret.trim_matches(is_swift_whitespace);
    if id.is_empty() || secret.is_empty() {
        return None;
    }
    Some(Credentials {
        access_key_id: id.to_owned(),
        secret_access_key: secret.to_owned(),
        region: "cn-beijing".into(),
    })
}

fn instant_from_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let whole = seconds.floor();
    let mut secs = whole as i64;
    let mut nanos = ((seconds - whole) * 1_000_000_000.0).round() as i64;
    if nanos >= 1_000_000_000 {
        secs = secs.checked_add(1)?;
        nanos -= 1_000_000_000;
    }
    if nanos < 0 {
        secs = secs.checked_sub(1)?;
        nanos += 1_000_000_000;
    }
    Instant::from_timestamp(secs, nanos as u32)
}

fn epoch_instant(value: f64) -> Option<Instant> {
    if value.is_nan() || value <= 0.0 {
        return None;
    }
    let seconds = if value >= 1e11 { value / 1000.0 } else { value };
    instant_from_seconds(seconds)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

pub(super) fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        let digest = Sha256::digest(key);
        for (slot, byte) in block.iter_mut().zip(digest.iter()) {
            *slot = *byte;
        }
    } else {
        for (slot, byte) in block.iter_mut().zip(key.iter()) {
            *slot = *byte;
        }
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for (pad, byte) in ipad.iter_mut().zip(block.iter()) {
        *pad ^= *byte;
    }
    for (pad, byte) in opad.iter_mut().zip(block.iter()) {
        *pad ^= *byte;
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_digest = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let out = outer.finalize();
    let mut result = [0u8; 32];
    for (slot, byte) in result.iter_mut().zip(out.iter()) {
        *slot = *byte;
    }
    result
}

fn encode(value: &str, keeping_slashes: bool) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for &byte in value.as_bytes() {
        let allowed = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'~')
            || (keeping_slashes && byte == b'/');
        if allowed {
            out.push(byte as char);
        } else {
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(value: &str) -> Vec<u8> {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        if byte == b'%' {
            if let (Some(&high), Some(&low)) = (bytes.get(index + 1), bytes.get(index + 2)) {
                if let (Some(high), Some(low)) = (hex_value(high), hex_value(low)) {
                    out.push(high * 16 + low);
                    index += 3;
                    continue;
                }
            }
        }
        out.push(byte);
        index += 1;
    }
    out
}

fn canonical_path(url: &Url) -> String {
    let decoded = percent_decode(url.path());
    let decoded = String::from_utf8_lossy(&decoded);
    let path = if decoded.is_empty() {
        "/".to_owned()
    } else {
        decoded.into_owned()
    };
    encode(&path, true)
}

fn canonical_query(url: &Url) -> String {
    let mut pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(name, value)| (encode(&name, false), encode(&value, false)))
        .collect();
    pairs.sort();
    pairs
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn sign_headers(
    method: &str,
    url: &str,
    body: &[u8],
    content_type: &str,
    credentials: &Credentials,
    date: Instant,
) -> Headers {
    let timestamp = date.format("%Y%m%dT%H%M%SZ").to_string();
    let day = date.format("%Y%m%d").to_string();
    let payload_hash = hex(&Sha256::digest(body));
    let parsed = Url::parse(url).ok();
    let host = parsed
        .as_ref()
        .and_then(Url::host_str)
        .unwrap_or_default()
        .to_owned();
    let path = parsed
        .as_ref()
        .map(canonical_path)
        .unwrap_or_else(|| "/".into());
    let query = parsed.as_ref().map(canonical_query).unwrap_or_default();
    let canonical_request = format!(
        "{method}\n{path}\n{query}\ncontent-type:{content_type}\nhost:{host}\nx-content-sha256:{payload_hash}\nx-date:{timestamp}\n\n{SIGNED_HEADERS}\n{payload_hash}"
    );
    let scope = format!("{day}/{}/{SERVICE}/{TERMINATOR}", credentials.region);
    let string_to_sign = format!(
        "{ALGORITHM}\n{timestamp}\n{scope}\n{}",
        hex(&Sha256::digest(canonical_request.as_bytes()))
    );
    let mut key = credentials.secret_access_key.as_bytes().to_vec();
    for step in [
        day.as_str(),
        credentials.region.as_str(),
        SERVICE,
        TERMINATOR,
    ] {
        key = hmac_sha256(&key, step.as_bytes()).to_vec();
    }
    let signature = hex(&hmac_sha256(&key, string_to_sign.as_bytes()));
    let mut headers = Headers::new();
    headers.insert("Content-Type".into(), content_type.into());
    headers.insert("Host".into(), host);
    headers.insert("X-Date".into(), timestamp);
    headers.insert("X-Content-Sha256".into(), payload_hash);
    headers.insert(
        "Authorization".into(),
        format!(
            "{ALGORITHM} Credential={}/{scope}, SignedHeaders={SIGNED_HEADERS}, Signature={signature}",
            credentials.access_key_id
        ),
    );
    headers
}

#[derive(Deserialize)]
struct CodingReply {
    #[serde(rename = "Result")]
    result: CodingPayload,
}

#[derive(Deserialize)]
struct CodingPayload {
    #[serde(rename = "QuotaUsage", default)]
    quota_usage: Option<Vec<CodingQuota>>,
}

#[derive(Deserialize)]
struct CodingQuota {
    #[serde(rename = "Level")]
    level: String,
    #[serde(rename = "Percent")]
    percent: f64,
    #[serde(rename = "ResetTimestamp")]
    reset_timestamp: Option<f64>,
}

#[derive(Deserialize)]
struct AgentReply {
    #[serde(rename = "Result")]
    result: AgentPayload,
}

#[derive(Deserialize)]
struct AgentPayload {
    #[serde(rename = "AFPFiveHour")]
    five_hour: Option<AgentWindow>,
    #[serde(rename = "AFPWeekly")]
    weekly: Option<AgentWindow>,
    #[serde(rename = "AFPMonthly")]
    monthly: Option<AgentWindow>,
}

#[derive(Deserialize)]
struct AgentWindow {
    #[serde(rename = "Quota")]
    quota: f64,
    #[serde(rename = "Used")]
    used: f64,
    #[serde(rename = "ResetTime")]
    reset_time: Option<f64>,
}

fn make_window(
    id: String,
    label: &str,
    used_percent: f64,
    scope: &str,
    resets_at: Option<Instant>,
) -> Option<UsageWindow> {
    let (kind, seconds, reports_length) = match label.to_lowercase().as_str() {
        "5h" | "5-hour" | "five_hour" | "session" => (Kind::FiveHour, 5 * 3600, true),
        "weekly" | "week" => (Kind::Weekly, 7 * 86_400, true),
        "monthly" | "month" => (Kind::Monthly, 30 * 86_400, false),
        _ => return None,
    };
    let used = (used_percent / 100.0).clamp(0.0, 1.0);
    let mut window = UsageWindow::new(id, kind, used, seconds, resets_at);
    window.scope = Some(scope.into());
    window.reports_length = reports_length;
    window.is_exhausted = used >= 1.0;
    Some(window)
}

fn coding_windows(data: &[u8]) -> Option<Vec<UsageWindow>> {
    let reply = serde_json::from_slice::<CodingReply>(data).ok()?;
    let mut windows: Vec<UsageWindow> = reply
        .result
        .quota_usage
        .unwrap_or_default()
        .into_iter()
        .filter_map(|quota| {
            let reset = quota.reset_timestamp.and_then(epoch_instant);
            make_window(
                format!("coding-plan.{}", quota.level.to_lowercase()),
                &quota.level,
                quota.percent,
                "Coding Plan",
                reset,
            )
        })
        .collect();
    windows.sort_by_key(|window| window.window_seconds);
    Some(windows)
}

fn agent_windows(data: &[u8]) -> Option<Vec<UsageWindow>> {
    let reply = serde_json::from_slice::<AgentReply>(data).ok()?;
    let AgentPayload {
        five_hour,
        weekly,
        monthly,
    } = reply.result;
    let named = [("5h", five_hour), ("weekly", weekly), ("monthly", monthly)];
    Some(
        named
            .into_iter()
            .filter_map(|(label, reported)| {
                let reported = reported?;
                if reported.quota.is_nan() || reported.quota <= 0.0 {
                    return None;
                }
                let reset = reported.reset_time.and_then(epoch_instant);
                make_window(
                    format!("agent-plan.{label}"),
                    label,
                    reported.used / reported.quota * 100.0,
                    "Agent Plan",
                    reset,
                )
            })
            .collect(),
    )
}

#[derive(Deserialize)]
struct ArkcliReply {
    items: Vec<ArkcliItem>,
}

#[derive(Deserialize)]
struct ArkcliItem {
    product: String,
    subscribed: Option<bool>,
    periods: Option<Vec<ArkcliPeriod>>,
    #[serde(rename = "updated_at")]
    updated_at: Option<f64>,
}

#[derive(Deserialize)]
struct ArkcliPeriod {
    label: String,
    percent: f64,
    #[serde(rename = "reset_at")]
    reset_at: Option<ArkcliStamp>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ArkcliStamp {
    Number(f64),
    Text(String),
}

impl ArkcliStamp {
    fn date(&self) -> Option<Instant> {
        match self {
            Self::Number(value) => epoch_instant(*value),
            Self::Text(text) => {
                if text.is_empty() {
                    return None;
                }
                chrono::DateTime::parse_from_rfc3339(text)
                    .ok()
                    .map(|date| date.to_utc())
            }
        }
    }
}

fn arkcli_plan_name(product: &str) -> Option<&'static str> {
    match product.to_lowercase().as_str() {
        "coding-plan" => Some("Coding Plan"),
        "agent-plan" => Some("Agent Plan"),
        "coding-plan-team" => Some("Coding Plan · Team"),
        "agent-plan-team" => Some("Agent Plan · Team"),
        _ => None,
    }
}

fn arkcli_windows(reply: &ArkcliReply) -> Vec<UsageWindow> {
    let mut out = vec![];
    for item in &reply.items {
        if item.subscribed == Some(false) {
            continue;
        }
        let Some(plan) = arkcli_plan_name(&item.product) else {
            continue;
        };
        let mut windows: Vec<UsageWindow> = item
            .periods
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter_map(|period| {
                make_window(
                    format!(
                        "{}.{}",
                        item.product.to_lowercase(),
                        period.label.to_lowercase()
                    ),
                    &period.label,
                    period.percent,
                    plan,
                    period.reset_at.as_ref().and_then(ArkcliStamp::date),
                )
            })
            .collect();
        windows.sort_by_key(|window| window.window_seconds);
        out.extend(windows);
    }
    out
}

fn arkcli_observed_at(reply: &ArkcliReply) -> Option<Instant> {
    reply
        .items
        .iter()
        .filter_map(|item| item.updated_at.and_then(epoch_instant))
        .max()
}

fn arkcli_reason(stderr: &str) -> Unavailability {
    const PHRASES: [&str; 10] = [
        "not signed in",
        "not logged in",
        "unauthorized",
        "unauthenticated",
        "auth login",
        "please login",
        "please log in",
        "login required",
        "credentials expired",
        "token expired",
    ];
    let text = stderr.to_lowercase();
    if PHRASES.iter().any(|phrase| text.contains(phrase)) {
        Unavailability::VolcengineSignInRequired
    } else {
        Unavailability::UnreadableReply
    }
}

fn command_name(binary: &Path, fallback: &str) -> String {
    binary
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}

async fn cli(ctx: &FetchContext<'_>) -> ProviderUsage {
    use Unavailability::*;
    let Some(binary) = ctx.env.processes.find("arkcli") else {
        return ProviderUsage::unavailable(ctx.account.clone(), VolcengineCLIMissing);
    };
    let command = Command {
        command: command_name(&binary, "arkcli"),
        arguments: vec![
            "usage".into(),
            "plan".into(),
            "--format".into(),
            "json".into(),
        ],
        stdin: None,
    };
    match ctx
        .env
        .processes
        .run_bounded(command, Duration::from_secs(15), 512 * 1024, &|| true)
        .await
    {
        Ok(output) => {
            if output.exit_code != 0 {
                return ProviderUsage::unavailable(
                    ctx.account.clone(),
                    arkcli_reason(&String::from_utf8_lossy(&output.stderr)),
                );
            }
            let Ok(reply) = serde_json::from_slice::<ArkcliReply>(&output.stdout) else {
                return ProviderUsage::unavailable(ctx.account.clone(), UnreadableReply);
            };
            let windows = arkcli_windows(&reply);
            if windows.is_empty() {
                return ProviderUsage::unavailable(ctx.account.clone(), NoLimitsReported);
            }
            let observed = arkcli_observed_at(&reply).unwrap_or_else(|| ctx.env.clock.now());
            let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(observed));
            usage.windows = windows;
            usage
        }
        Err(ProcessError::TimedOut) => ProviderUsage::unavailable(ctx.account.clone(), Unreachable),
        Err(_) => ProviderUsage::unavailable(ctx.account.clone(), VolcengineCLIMissing),
    }
}

async fn signed(ctx: &FetchContext<'_>, credentials: &Credentials) -> ProviderUsage {
    let coding = decode_ask(ctx, CODING_PLAN_URL, credentials, coding_windows).await;
    let agent = decode_ask(ctx, AGENT_PLAN_URL, credentials, agent_windows).await;
    let (coding, agent) = match (coding, agent) {
        (Err(coding_reason), Err(agent_reason)) => {
            let reason = if coding_reason == Unavailability::ApiKeyRefused
                || coding_reason == Unavailability::RateLimited
            {
                coding_reason
            } else if agent_reason == Unavailability::ApiKeyRefused
                || agent_reason == Unavailability::RateLimited
            {
                agent_reason
            } else {
                coding_reason
            };
            return ProviderUsage::unavailable(ctx.account.clone(), reason);
        }
        (coding, agent) => (coding, agent),
    };
    let mut windows = Vec::new();
    if let Ok(mut items) = coding {
        windows.append(&mut items);
    }
    if let Ok(mut items) = agent {
        windows.append(&mut items);
    }
    if windows.is_empty() {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(ctx.env.clock.now()));
    usage.windows = windows;
    usage
}

fn recording_after(
    mut usage: ProviderUsage,
    route: UsageRoute,
    earlier: Vec<Attempt>,
) -> ProviderUsage {
    usage.origin = usage.reports_something().then_some(route);
    let state = usage.state;
    usage.attempts = earlier;
    usage.attempts.push(Attempt {
        route,
        state,
        discarded_for_account_mismatch: false,
    });
    usage
}

fn recording(usage: ProviderUsage, route: UsageRoute) -> ProviderUsage {
    recording_after(usage, route, Vec::new())
}

async fn ask_body(
    ctx: &FetchContext<'_>,
    url: &str,
    credentials: &Credentials,
) -> Result<Vec<u8>, Unavailability> {
    let now = ctx.env.clock.now();
    let mut request = Request::get(url);
    request.timeout = Duration::from_secs(12);
    request.headers = sign_headers("GET", url, &[], CONTENT_TYPE, credentials, now);
    let reply = ctx
        .env
        .http
        .send(request)
        .await
        .map_err(|_| Unavailability::Unreachable)?;
    match reply.status {
        200 => Ok(reply.body),
        401 | 403 => Err(Unavailability::ApiKeyRefused),
        429 => Err(Unavailability::RateLimited),
        404 => Err(Unavailability::NoLimitsReported),
        _ => Err(Unavailability::ServerError),
    }
}

async fn decode_ask(
    ctx: &FetchContext<'_>,
    url: &str,
    credentials: &Credentials,
    decode: fn(&[u8]) -> Option<Vec<UsageWindow>>,
) -> Result<Vec<UsageWindow>, Unavailability> {
    let body = ask_body(ctx, url, credentials).await?;
    decode(&body).ok_or(Unavailability::UnreadableReply)
}

#[async_trait]
impl UsageProvider for Volcengine {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        use Unavailability::*;
        use UsageSource::*;
        let entered = ctx.credential.as_deref().map(str::trim).unwrap_or("");
        let credentials = credentials_from(ctx.credential.as_deref());
        let has_unreadable_key = credentials.is_none() && !entered.is_empty();
        match ctx.source {
            Endpoint => {
                let Some(credentials) = credentials.as_ref() else {
                    let reason = if has_unreadable_key {
                        ApiKeyRefused
                    } else {
                        ApiKeyMissing
                    };
                    return recording(
                        ProviderUsage::unavailable(ctx.account, reason),
                        UsageRoute::Endpoint,
                    );
                };
                let usage = signed(&ctx, credentials).await;
                recording(usage, UsageRoute::Endpoint)
            }
            Tooling => {
                let usage = cli(&ctx).await;
                recording(usage, UsageRoute::ArkCLI)
            }
            _ => {
                if credentials.is_none() && has_unreadable_key {
                    return recording(
                        ProviderUsage::unavailable(ctx.account, ApiKeyRefused),
                        UsageRoute::Endpoint,
                    );
                }
                let Some(credentials) = credentials.as_ref() else {
                    let usage = cli(&ctx).await;
                    return recording(usage, UsageRoute::ArkCLI);
                };
                let keyed = recording(signed(&ctx, credentials).await, UsageRoute::Endpoint);
                if matches!(
                    keyed.state,
                    State::Unavailable {
                        reason: Unreachable
                    }
                ) {
                    let earlier = keyed.attempts.clone();
                    let usage = cli(&ctx).await;
                    return recording_after(usage, UsageRoute::ArkCLI, earlier);
                }
                keyed
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, SecondsFormat};

    fn test_credentials() -> Credentials {
        Credentials {
            access_key_id: "AKLTTestAccessKeyId".into(),
            secret_access_key: "dGVzdC1zZWNyZXQtYWNjZXNzLWtleQ==".into(),
            region: "cn-beijing".into(),
        }
    }

    fn test_date() -> Instant {
        DateTime::from_timestamp(1_788_773_400, 0).expect("date")
    }

    fn default_url() -> &'static str {
        "https://open.volcengineapi.com/?Action=GetCodingPlanUsage&Version=2024-01-01"
    }

    fn signed_headers(url: &str, body: &[u8]) -> Headers {
        sign_headers(
            "GET",
            url,
            body,
            CONTENT_TYPE,
            &test_credentials(),
            test_date(),
        )
    }

    fn stamp(instant: Instant) -> String {
        instant.to_rfc3339_opts(SecondsFormat::Millis, true)
    }

    // VolcengineParsingTests.plansBecomeScopedWindows, percentIsUsedNotRemaining,
    // exhaustedAtItsOwnCeiling, unsubscribedAndUnknownPlansAreDropped, aFailedBucketIsSkipped
    #[test]
    fn arkcli_windows_from_fixture() {
        let body =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/volcengine-arkcli-usage.json");
        let reply: ArkcliReply = serde_json::from_slice(body).expect("reply");
        let windows = arkcli_windows(&reply);
        let ids: Vec<&str> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "coding-plan.5h",
                "coding-plan.weekly",
                "coding-plan.monthly",
                "agent-plan.5h"
            ]
        );
        let scopes: Vec<&str> = windows.iter().filter_map(|w| w.scope.as_deref()).collect();
        assert_eq!(
            scopes,
            ["Coding Plan", "Coding Plan", "Coding Plan", "Agent Plan"]
        );
        let kinds: Vec<Kind> = windows.iter().map(|w| w.kind).collect();
        assert_eq!(
            kinds,
            [Kind::FiveHour, Kind::Weekly, Kind::Monthly, Kind::FiveHour]
        );
        let weekly = windows
            .iter()
            .find(|w| w.id == "coding-plan.weekly")
            .expect("weekly");
        assert!((weekly.used_fraction - 0.415).abs() < 0.000_001);
        assert!(!weekly.is_exhausted);
        let spent = windows
            .iter()
            .find(|w| w.id == "agent-plan.5h")
            .expect("agent");
        assert!(spent.is_exhausted);
        let monthly = windows
            .iter()
            .find(|w| w.id == "coding-plan.monthly")
            .expect("monthly");
        assert!(!monthly.reports_length);
    }

    // VolcengineParsingTests.resetTimesInBothForms, observedAtHandlesBothUnits
    #[test]
    fn arkcli_resets_and_observed_at() {
        let body =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/volcengine-arkcli-usage.json");
        let reply: ArkcliReply = serde_json::from_slice(body).expect("reply");
        let windows = arkcli_windows(&reply);
        let weekly = windows
            .iter()
            .find(|w| w.id == "coding-plan.weekly")
            .expect("weekly");
        let expected = chrono::DateTime::parse_from_rfc3339("2026-09-11T06:11:46Z")
            .expect("date")
            .to_utc();
        assert_eq!(weekly.resets_at, Some(expected));
        let five = windows
            .iter()
            .find(|w| w.id == "coding-plan.5h")
            .expect("five");
        assert_eq!(
            five.resets_at,
            Some(DateTime::from_timestamp(1_788_780_000, 0).expect("date"))
        );
        assert_eq!(
            arkcli_observed_at(&reply),
            Some(DateTime::from_timestamp(1_788_773_400, 0).expect("date"))
        );
    }

    // VolcengineProcessTests.signedOutPhrases, helpTextIsNotSignedOut
    #[test]
    fn arkcli_exit_reasons() {
        for stderr in [
            "Error: not signed in",
            "please run `arkcli auth login`",
            "unauthorized",
            "credentials expired",
        ] {
            assert_eq!(
                arkcli_reason(stderr),
                Unavailability::VolcengineSignInRequired,
                "missed: {stderr}"
            );
        }
        let usage = "Usage: arkcli [command]\n\nAvailable commands:\n  auth        Manage authentication\n  usage       Show plan usage\n";
        assert_eq!(arkcli_reason(usage), Unavailability::UnreadableReply);
        assert_eq!(
            arkcli_reason("unknown flag: --format"),
            Unavailability::UnreadableReply
        );
        assert_eq!(arkcli_reason(""), Unavailability::UnreadableReply);
    }

    // VolcengineSignerTests.stampsAreUTC, VolcengineSignerTests.credentialScope
    #[test]
    fn stamps_and_scope() {
        let headers = signed_headers(default_url(), &[]);
        assert_eq!(
            headers.get("X-Date").map(String::as_str),
            Some("20260907T093000Z")
        );
        let authorization = headers.get("Authorization").expect("authorization");
        assert!(
            authorization
                .contains("Credential=AKLTTestAccessKeyId/20260907/cn-beijing/ark/request")
        );
        assert!(authorization.starts_with("HMAC-SHA256 Credential="));
        assert!(authorization.contains("/ark/request,"));
        assert!(!authorization.contains("aws4_request"));
    }

    // VolcengineSignerTests.signedHeaderList, VolcengineSignerTests.hostHeader
    #[test]
    fn signed_header_list_and_host() {
        let headers = signed_headers(default_url(), &[]);
        let authorization = headers.get("Authorization").expect("authorization");
        assert!(authorization.contains("SignedHeaders=content-type;host;x-content-sha256;x-date,"));
        assert_eq!(
            headers.get("Host").map(String::as_str),
            Some("open.volcengineapi.com")
        );
        for name in ["Content-Type", "Host", "X-Content-Sha256", "X-Date"] {
            assert!(headers.contains_key(name));
        }
    }

    // VolcengineSignerTests.emptyBodyHash
    #[test]
    fn empty_body_hash() {
        let headers = signed_headers(default_url(), &[]);
        assert_eq!(
            headers.get("X-Content-Sha256").map(String::as_str),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
    }

    // VolcengineSignerTests.queryIsCanonicalised
    #[test]
    fn query_canonicalised() {
        let forwards = signed_headers("https://open.volcengineapi.com/?Action=A&Version=B", &[]);
        let backwards = signed_headers("https://open.volcengineapi.com/?Version=B&Action=A", &[]);
        assert_eq!(
            forwards.get("Authorization"),
            backwards.get("Authorization")
        );
    }

    // VolcengineSignerTests.encodingRules
    #[test]
    fn encoding_rules() {
        let tilde = signed_headers("https://open.volcengineapi.com/?Action=a~b", &[]);
        let space = signed_headers("https://open.volcengineapi.com/?Action=a%20b", &[]);
        let signed_tilde = tilde.get("Authorization").expect("tilde");
        let signed_space = space.get("Authorization").expect("space");
        assert_ne!(signed_tilde, signed_space);
        assert_ne!(
            signed_tilde,
            signed_headers(default_url(), &[])
                .get("Authorization")
                .expect("default")
        );
    }

    // VolcengineSignerTests.bodyIsSigned
    #[test]
    fn body_is_signed() {
        let empty = signed_headers(default_url(), &[]);
        let filled = signed_headers(default_url(), b"{}");
        assert_ne!(empty.get("Authorization"), filled.get("Authorization"));
    }

    // VolcengineSignerTests.crossChecked, VolcengineSignerTests.signingKeyDerivation
    #[test]
    fn cross_checked_signature() {
        let headers = signed_headers(default_url(), &[]);
        assert_eq!(
            headers.get("Authorization").map(String::as_str),
            Some(
                "HMAC-SHA256 Credential=AKLTTestAccessKeyId/20260907/cn-beijing/ark/request, SignedHeaders=content-type;host;x-content-sha256;x-date, Signature=3bc6ebb4fd6da065cae0c05dbfc35285cdced26090d7c0aea87b2f2330cd031d"
            )
        );
    }

    // VolcengineParsingTests.codingPlanReply
    #[test]
    fn coding_plan_reply() {
        let json = r#"{
          "ResponseMetadata": { "RequestId": "fixture" },
          "Result": {
            "Status": "Active",
            "UpdateTimestamp": 1788773400,
            "QuotaUsage": [
              { "Level": "weekly", "Percent": 41.5, "ResetTimestamp": 1789085506 },
              { "Level": "5h", "Percent": 12, "ResetTimestamp": 1788780000 },
              { "Level": "fortnightly", "Percent": 3, "ResetTimestamp": 1789085506 }
            ]
          }
        }"#;
        let windows = coding_windows(json.as_bytes()).expect("windows");
        let ids: Vec<_> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["coding-plan.5h", "coding-plan.weekly"]);
        assert!(
            windows
                .iter()
                .all(|w| w.scope.as_deref() == Some("Coding Plan"))
        );
        assert!(!windows.iter().any(|w| w.id.contains("fortnightly")));
        let weekly = windows
            .iter()
            .find(|w| w.id == "coding-plan.weekly")
            .expect("weekly");
        assert!((weekly.used_fraction - 0.415).abs() < 0.000_001);
        assert_eq!(weekly.kind, Kind::Weekly);
        assert_eq!(
            stamp(weekly.resets_at.expect("reset")),
            "2026-09-11T00:11:46.000Z"
        );
        let five = windows
            .iter()
            .find(|w| w.id == "coding-plan.5h")
            .expect("5h");
        assert_eq!(
            five.resets_at,
            Some(DateTime::from_timestamp(1_788_780_000, 0).expect("reset"))
        );
        assert!(weekly.reports_length);
    }

    // VolcengineParsingTests.codingPlanWithoutQuota
    #[test]
    fn coding_plan_without_quota() {
        let data = br#"{"Result":{"Status":"Reclaimed"}}"#;
        assert_eq!(coding_windows(data).map(|w| w.len()), Some(0));
    }

    // VolcengineParsingTests.agentPlanReply
    #[test]
    fn agent_plan_reply() {
        let json = r#"{
          "Result": {
            "AFPFiveHour": { "Quota": 1000, "Used": 250, "ResetTime": 1788780000 },
            "AFPWeekly": { "Quota": 20000, "Used": 0, "ResetTime": 1789085506 },
            "AFPMonthly": { "Quota": 0, "Used": 0, "ResetTime": 0 },
            "AFPDaily": { "Quota": 500, "Used": 100, "ResetTime": 1788800000 }
          }
        }"#;
        let windows = agent_windows(json.as_bytes()).expect("windows");
        let ids: Vec<_> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["agent-plan.5h", "agent-plan.weekly"]);
        assert!((windows[0].used_fraction - 0.25).abs() < 0.000_001);
        assert_eq!(windows[1].used_fraction, 0.0);
        assert!(!windows.iter().any(|w| w.id.contains("monthly")));
        assert!(!windows.iter().any(|w| w.id.contains("daily")));
    }

    // VolcengineParsingTests.malformedRepliesAreRejected
    #[test]
    fn malformed_replies_are_rejected() {
        assert!(coding_windows(b"not json").is_none());
        assert!(agent_windows(b"not json").is_none());
    }

    // VolcengineParsingTests.credentialsAreSplitOnce
    #[test]
    fn credentials_are_split_once() {
        let parsed = credentials_from(Some(" AKLTabc : secret:with:colons ")).expect("parsed");
        assert_eq!(parsed.access_key_id, "AKLTabc");
        assert_eq!(parsed.secret_access_key, "secret:with:colons");
        assert_eq!(parsed.region, "cn-beijing");
    }

    // VolcengineParsingTests.incompleteCredentialsAreRefused
    #[test]
    fn incomplete_credentials_are_refused() {
        for entered in ["", "   ", "AKLTabc", "AKLTabc:", ":secret", ":"] {
            assert!(
                credentials_from(Some(entered)).is_none(),
                "accepted {entered}"
            );
        }
        assert!(credentials_from(None).is_none());
    }
}

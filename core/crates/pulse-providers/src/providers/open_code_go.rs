use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageRoute, UsageSource,
    UsageWindow,
};
use pulse_platform::{Env, Request};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;

pub struct OpenCodeGo;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::OpenCodeGo,
    display_name: "OpenCode Go",
    billing: Billing::Subscription,
    icon_resource: "opencode",
    credential: Credential::ApiKey { optional: true },
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::ApiKey,
        UsageSource::BrowserSession,
    ],
    sites: &[],
    setup_slug: "opencode-go",
    discovery_paths: &[".local/share/opencode/auth.json"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://opencode.ai/zen/go/v1/usage";
const CONSOLE_ORGS: &str = "https://opencode.ai/console/api/orgs";
const CONSOLE_STATUS: &str = "https://opencode.ai/console/api/go/status";

#[derive(Deserialize)]
struct Reply {
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    rolling: Option<Window>,
    weekly: Option<Window>,
    monthly: Option<Window>,
}

#[derive(Deserialize)]
struct Window {
    status: Option<String>,
    percent: Option<f64>,
    #[serde(rename = "resetsAt")]
    resets_at: Option<String>,
}

#[derive(Deserialize)]
struct Failure {
    error: Option<Detail>,
}

#[derive(Deserialize)]
struct Detail {
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct ConsoleStatus {
    product: Option<String>,
    access: Option<Access>,
}

#[derive(Deserialize)]
struct Access {
    #[serde(rename = "startsAt")]
    starts_at: Option<String>,
    #[serde(rename = "endsAt")]
    ends_at: Option<String>,
    meters: Option<Meters>,
}

#[derive(Deserialize)]
struct Meters {
    #[serde(rename = "fiveHour")]
    five_hour: Option<Meter>,
    week: Option<Meter>,
    month: Option<Meter>,
}

#[derive(Deserialize)]
struct Meter {
    #[serde(rename = "startsAt")]
    starts_at: Option<String>,
    #[serde(rename = "resetsAt")]
    resets_at: Option<String>,
    #[serde(rename = "limitMicroCents")]
    limit_micro_cents: Option<String>,
    #[serde(rename = "usedMicroCents")]
    used_micro_cents: Option<String>,
}

#[derive(Deserialize)]
struct Workspace {
    id: String,
    #[allow(dead_code)]
    name: Option<String>,
}

enum Resolved {
    Workspace(String),
    SignedOut,
    Failed,
}

enum WorkspaceFailure {
    SignedOut,
    Failed,
}

#[derive(Default)]
struct ConsoleWorkspaceCache(Mutex<WorkspaceCacheState>);

#[derive(Default)]
struct WorkspaceCacheState {
    cookie_hash: Option<String>,
    workspace: Option<String>,
    memo_key: Option<String>,
}

impl ConsoleWorkspaceCache {
    fn cached_for(&self, cookie_hash: &str) -> Option<String> {
        let state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        (state.cookie_hash.as_deref() == Some(cookie_hash))
            .then(|| state.workspace.clone())
            .flatten()
    }

    fn remember(&self, cookie_hash: &str, workspace: &str) {
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.cookie_hash = Some(cookie_hash.to_owned());
        state.workspace = Some(workspace.to_owned());
    }
}

fn is_entitlement_error(body: &[u8]) -> bool {
    serde_json::from_slice::<Failure>(body)
        .ok()
        .and_then(|failure| failure.error)
        .and_then(|detail| detail.kind)
        .is_some_and(|kind| kind == "EntitlementError")
}

/// Why the usage endpoint said no, or `None` for a 200.
fn refusal(status: u16, body: &[u8]) -> Option<Unavailability> {
    match status {
        200 => None,
        403 if is_entitlement_error(body) => Some(Unavailability::NoPlan),
        401 | 403 => Some(Unavailability::ApiKeyRefused),
        429 => Some(Unavailability::RateLimited),
        _ => Some(Unavailability::ServerError),
    }
}

/// Per call; stamps carry milliseconds or bare seconds.
fn date(text: &str) -> Option<Instant> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

/// Shortest window first.
fn windows(reply: &Reply) -> Vec<UsageWindow> {
    let Some(usage) = reply.usage.as_ref() else {
        return vec![];
    };
    [
        window(
            usage.rolling.as_ref(),
            "rolling",
            Kind::FiveHour,
            5 * 3_600,
            true,
        ),
        window(
            usage.weekly.as_ref(),
            "weekly",
            Kind::Weekly,
            7 * 86_400,
            true,
        ),
        // A month is not thirty days: the length only orders the row.
        window(
            usage.monthly.as_ref(),
            "monthly",
            Kind::Monthly,
            30 * 86_400,
            false,
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn window(
    reported: Option<&Window>,
    id: &str,
    kind: Kind,
    seconds: i64,
    reports_length: bool,
) -> Option<UsageWindow> {
    let reported = reported?;
    let percent = reported.percent?;
    let mut window = UsageWindow::new(
        id,
        kind,
        (percent / 100.).clamp(0., 1.),
        seconds,
        reported.resets_at.as_deref().and_then(date),
    );
    window.reports_length = reports_length;
    // The provider's verdict, not inferred; anything but "ok" is spent.
    window.is_exhausted = reported.status.as_deref().unwrap_or("ok").to_lowercase() != "ok";
    Some(window)
}

fn decimal(text: &str) -> Option<f64> {
    text.parse::<f64>().ok().filter(|value| value.is_finite())
}

fn console_window(
    meter: Option<&Meter>,
    id: &str,
    kind: Kind,
    seconds: i64,
    starts_at: Option<&str>,
) -> Option<UsageWindow> {
    let meter = meter?;
    let limit = decimal(meter.limit_micro_cents.as_deref()?)?;
    if limit <= 0.0 {
        return None;
    }
    let used = decimal(meter.used_micro_cents.as_deref()?)?;
    let fraction = used / limit;
    let resets = meter.resets_at.as_deref().and_then(date);
    let start = starts_at.and_then(date);
    let measured = resets
        .zip(start)
        .map(|(end, start)| (end - start).num_seconds())
        .filter(|seconds| *seconds > 0);
    let mut window = UsageWindow::new(
        id,
        kind,
        fraction.clamp(0.0, 1.0),
        measured.unwrap_or(seconds),
        resets,
    );
    window.reports_length = measured.is_some();
    window.is_exhausted = used >= limit;
    Some(window)
}

fn console_windows(status: &ConsoleStatus) -> Vec<UsageWindow> {
    let Some(access) = status.access.as_ref() else {
        return vec![];
    };
    let Some(meters) = access.meters.as_ref() else {
        return vec![];
    };
    let month_reset = meters
        .month
        .as_ref()
        .and_then(|meter| meter.resets_at.as_deref());
    let period_start = if access.ends_at.as_deref() == month_reset {
        access.starts_at.as_deref()
    } else {
        None
    };
    [
        console_window(
            meters.five_hour.as_ref(),
            "rolling",
            Kind::FiveHour,
            5 * 3_600,
            meters
                .five_hour
                .as_ref()
                .and_then(|meter| meter.starts_at.as_deref()),
        ),
        console_window(
            meters.week.as_ref(),
            "weekly",
            Kind::Weekly,
            7 * 86_400,
            meters
                .week
                .as_ref()
                .and_then(|meter| meter.starts_at.as_deref()),
        ),
        console_window(
            meters.month.as_ref(),
            "monthly",
            Kind::Monthly,
            30 * 86_400,
            period_start,
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn short_text(body: &[u8]) -> String {
    let length = body.len().min(64);
    String::from_utf8_lossy(body.get(..length).unwrap_or(&[])).into_owned()
}

fn stored_key(ctx: &FetchContext<'_>) -> Option<String> {
    let path = ctx.env.paths.home().join(".local/share/opencode/auth.json");
    let data = ctx.env.files.read(&path)?;
    let root: Value = serde_json::from_slice(&data).ok()?;
    let key = root.get("opencode-go")?.get("key")?.as_str()?.to_owned();
    (!key.is_empty()).then_some(key)
}

async fn workspaces(env: &Env, cookie: &str) -> Result<Vec<Workspace>, WorkspaceFailure> {
    let mut request = Request::get(CONSOLE_ORGS);
    request.timeout = Duration::from_secs(15);
    request.headers.insert("Cookie".into(), cookie.into());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    let reply = env
        .http
        .send(request)
        .await
        .map_err(|_| WorkspaceFailure::Failed)?;
    match reply.status {
        200 => {}
        401 | 403 => return Err(WorkspaceFailure::SignedOut),
        _ => return Err(WorkspaceFailure::Failed),
    }
    match serde_json::from_slice::<Vec<Workspace>>(&reply.body) {
        Ok(list) => Ok(list
            .into_iter()
            .filter(|workspace| !workspace.id.is_empty())
            .collect()),
        Err(_) => {
            if short_text(&reply.body).contains('<') {
                Err(WorkspaceFailure::SignedOut)
            } else {
                Err(WorkspaceFailure::Failed)
            }
        }
    }
}

async fn has_go_access(env: &Env, cookie: &str, org: &str) -> bool {
    let mut request = Request::get(CONSOLE_STATUS);
    request.timeout = Duration::from_secs(15);
    request.headers.insert("Cookie".into(), cookie.into());
    request.headers.insert("x-org-id".into(), org.into());
    let Ok(reply) = env.http.send(request).await else {
        return false;
    };
    if reply.status != 200 {
        return false;
    }
    serde_json::from_slice::<ConsoleStatus>(&reply.body)
        .ok()
        .is_some_and(|status| status.access.is_some())
}

async fn resolve_workspace(env: &Env, cookie: &str) -> Resolved {
    let cookie_hash = profile_http::fingerprint(cookie);
    let cache = env.runtime.shared::<ConsoleWorkspaceCache>();
    if let Some(id) = cache.cached_for(&cookie_hash) {
        return Resolved::Workspace(id);
    }
    let list = match workspaces(env, cookie).await {
        Ok(list) => list,
        Err(WorkspaceFailure::SignedOut) => return Resolved::SignedOut,
        Err(WorkspaceFailure::Failed) => return Resolved::Failed,
    };
    let Some(first) = list.first() else {
        return Resolved::Failed;
    };
    if list.len() == 1 {
        let id = first.id.clone();
        cache.remember(&cookie_hash, &id);
        return Resolved::Workspace(id);
    }
    for workspace in &list {
        if has_go_access(env, cookie, &workspace.id).await {
            let id = workspace.id.clone();
            cache.remember(&cookie_hash, &id);
            return Resolved::Workspace(id);
        }
    }
    Resolved::Workspace(first.id.clone())
}

/// The workspace the console's session is asked about, by the same choice the
/// limits use. `Err(true)` when the session is turned away.
pub async fn console_workspace(env: &Env, cookie: &str) -> Result<String, bool> {
    match resolve_workspace(env, cookie).await {
        Resolved::Workspace(id) => Ok(id),
        Resolved::SignedOut => Err(true),
        Resolved::Failed => Err(false),
    }
}

fn sync_workspace_memo(ctx: &FetchContext<'_>) {
    let cache = ctx.env.runtime.shared::<ConsoleWorkspaceCache>();
    let effective_cookie = if ctx.source == UsageSource::BrowserSession {
        ctx.credential.as_deref()
    } else {
        ctx.settings.get("console").and_then(Value::as_str)
    };
    let mut state = cache.0.lock().unwrap_or_else(|error| error.into_inner());
    // A failed lookup leaves the previous session's cache intact. Publish
    // it only for that session, just like cached_for() above.
    let desired = effective_cookie
        .map(profile_http::fingerprint)
        .filter(|hash| state.cookie_hash.as_ref() == Some(hash))
        .zip(state.workspace.clone())
        .map(|(hash, workspace)| (format!("openCodeGo.workspace.{hash}"), workspace));
    if let Some(previous) = state.memo_key.as_deref() {
        if desired.as_ref().map(|(key, _)| key.as_str()) != Some(previous) {
            ctx.env.memo.set(previous, None);
        }
    }
    match desired {
        Some((key, workspace)) => {
            ctx.env.memo.set(&key, Some(workspace));
            state.memo_key = Some(key);
        }
        None => state.memo_key = None,
    }
}

async fn fetch_key(ctx: &FetchContext<'_>, key: &str) -> ProviderUsage {
    let mut request = Request::get(ENDPOINT);
    request
        .headers
        .insert("Authorization".into(), format!("Bearer {key}"));
    let reply = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(_) => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::Unreachable);
        }
    };
    if let Some(reason) = refusal(reply.status, &reply.body) {
        return ProviderUsage::unavailable(ctx.account.clone(), reason);
    }
    let Ok(decoded) = serde_json::from_slice::<Reply>(&reply.body) else {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::UnreadableReply);
    };
    let windows = windows(&decoded);
    if windows.is_empty() {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(ctx.env.clock.now()));
    usage.windows = windows;
    usage
}

async fn fetch_console(ctx: &FetchContext<'_>, cookie: &str) -> ProviderUsage {
    let org = match resolve_workspace(ctx.env, cookie).await {
        Resolved::Workspace(id) => id,
        Resolved::SignedOut => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::SessionExpired);
        }
        Resolved::Failed => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ServerError);
        }
    };
    let mut request = Request::get(CONSOLE_STATUS);
    request.timeout = Duration::from_secs(15);
    request.headers.insert("Cookie".into(), cookie.into());
    request.headers.insert("x-org-id".into(), org);
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    let reply = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(_) => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::Unreachable);
        }
    };
    match reply.status {
        200 => {}
        401 | 403 => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::SessionExpired);
        }
        429 => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::RateLimited);
        }
        _ => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ServerError);
        }
    }
    let status: ConsoleStatus = match serde_json::from_slice(&reply.body) {
        Ok(status) => status,
        Err(_) => {
            let reason = if short_text(&reply.body).contains('<') {
                Unavailability::SessionExpired
            } else {
                Unavailability::UnreadableReply
            };
            return ProviderUsage::unavailable(ctx.account.clone(), reason);
        }
    };
    let windows = console_windows(&status);
    if windows.is_empty() {
        let reason = if status.access.is_none() {
            Unavailability::NoPlan
        } else {
            Unavailability::NoLimitsReported
        };
        return ProviderUsage::unavailable(ctx.account.clone(), reason);
    }
    let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(ctx.env.clock.now()));
    usage.windows = windows;
    usage.plan = (status.product.as_deref() == Some("go")).then(|| "Go".into());
    usage.origin = Some(UsageRoute::WebSession);
    usage
}

async fn fetch_service(ctx: &FetchContext<'_>) -> ProviderUsage {
    let usage = fetch_service_inner(ctx).await;
    sync_workspace_memo(ctx);
    usage
}

async fn fetch_service_inner(ctx: &FetchContext<'_>) -> ProviderUsage {
    if ctx.source == UsageSource::BrowserSession {
        let Some(cookie) = ctx.credential.as_deref() else {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::SessionMissing);
        };
        return fetch_console(ctx, cookie).await;
    }
    let console_cookie = ctx
        .settings
        .get("console")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if ctx.source == UsageSource::ApiKey {
        let Some(key) = ctx
            .credential
            .as_deref()
            .filter(|key| !key.is_empty())
            .map(str::to_owned)
            .or_else(|| stored_key(ctx))
        else {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyMissing);
        };
        return fetch_key(ctx, &key).await;
    }
    let key = ctx
        .credential
        .as_deref()
        .filter(|key| !key.is_empty())
        .map(str::to_owned)
        .or_else(|| stored_key(ctx));
    let Some(key) = key else {
        if let Some(cookie) = console_cookie {
            return fetch_console(ctx, &cookie).await;
        }
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyMissing);
    };
    let by_key = fetch_key(ctx, &key).await;
    if let State::Unavailable { reason } = by_key.state
        && [
            Unavailability::ApiKeyRefused,
            Unavailability::NoPlan,
            Unavailability::Unreachable,
            Unavailability::ServerError,
            Unavailability::UnreadableReply,
        ]
        .contains(&reason)
        && let Some(cookie) = console_cookie
    {
        let by_console = fetch_console(ctx, &cookie).await;
        if matches!(by_console.state, State::Live) {
            return by_console;
        }
    }
    by_key
}

#[async_trait]
impl UsageProvider for OpenCodeGo {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        fetch_service(&ctx).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: &str = r#"{
      "usage": {
        "rolling": { "status": "ok", "percent": 42.5, "resetsAt": "2026-09-26T18:00:00.000Z" },
        "weekly": { "status": "ok", "percent": 10, "resetsAt": "2026-10-01T00:00:00.000Z" },
        "monthly": { "status": "ok", "percent": 5, "resetsAt": "2026-10-01T00:00:00Z" }
      }
    }"#;
    const PARTIAL: &str = r#"{
      "usage": {
        "rolling": { "status": "ok", "percent": 12, "resetsAt": "2026-09-26T18:00:00.000Z" },
        "weekly": { "status": "ok", "resetsAt": "2026-10-01T00:00:00.000Z" }
      }
    }"#;
    const EMPTY: &str = r#"{ "usage": {} }"#;
    const BLOCKED: &str = r#"{
      "usage": {
        "rolling": { "status": "rate_limited", "percent": 8, "resetsAt": "2026-09-26T18:00:00.000Z" }
      }
    }"#;

    fn decode(json: &str) -> Result<Reply, serde_json::Error> {
        serde_json::from_str(json)
    }

    // OpenCodeGoParsingTests.normalReply
    #[test]
    fn normal_reply() {
        let reply = decode(NORMAL).unwrap();
        let windows = windows(&reply);
        let ids: Vec<&str> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["rolling", "weekly", "monthly"]);
        let kinds: Vec<Kind> = windows.iter().map(|w| w.kind).collect();
        assert_eq!(kinds, [Kind::FiveHour, Kind::Weekly, Kind::Monthly]);
        assert!((windows[0].used_fraction - 0.425).abs() < 0.000_001);
        assert!((windows[1].used_fraction - 0.10).abs() < 0.000_001);
        assert!((windows[2].used_fraction - 0.05).abs() < 0.000_001);
        assert!(windows.iter().all(|w| !w.is_exhausted));
        let lengths: Vec<bool> = windows.iter().map(|w| w.reports_length).collect();
        assert_eq!(lengths, [true, true, false]);
        assert_eq!(
            windows[0].resets_at,
            Some("2026-09-26T18:00:00Z".parse::<Instant>().unwrap())
        );
        assert_eq!(
            windows[2].resets_at,
            Some("2026-10-01T00:00:00Z".parse::<Instant>().unwrap())
        );
    }

    // OpenCodeGoParsingTests.partialReplyDropsOnlyTheMissingWindow
    #[test]
    fn partial_reply_drops_only_the_missing_window() {
        let windows = windows(&decode(PARTIAL).unwrap());
        let ids: Vec<&str> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["rolling"]);
        assert!((windows[0].used_fraction - 0.12).abs() < 0.000_001);
    }

    // OpenCodeGoParsingTests.emptyUsageBlockDrawsNothing
    #[test]
    fn empty_usage_block_draws_nothing() {
        assert!(windows(&decode(EMPTY).unwrap()).is_empty());
    }

    // OpenCodeGoParsingTests.noUsageKeyDrawsNothing
    #[test]
    fn no_usage_key_draws_nothing() {
        assert!(windows(&decode("{}").unwrap()).is_empty());
    }

    // OpenCodeGoParsingTests.nonOkStatusIsExhausted
    #[test]
    fn non_ok_status_is_exhausted() {
        let windows = windows(&decode(BLOCKED).unwrap());
        let rolling = windows.iter().find(|w| w.id == "rolling").unwrap();
        assert!((rolling.used_fraction - 0.08).abs() < 0.000_001);
        assert!(rolling.is_exhausted);
    }

    // OpenCodeGoParsingTests.missingStatusDefaultsToOK
    #[test]
    fn missing_status_defaults_to_ok() {
        let reply =
            decode(r#"{"usage":{"rolling":{"percent":1,"resetsAt":"2026-09-26T18:00:00.000Z"}}}"#)
                .unwrap();
        let windows = windows(&reply);
        assert!(!windows.first().unwrap().is_exhausted);
    }

    // OpenCodeGoParsingTests.garbageReplyFailsToDecode
    #[test]
    fn garbage_reply_fails_to_decode() {
        assert!(decode("not json at all").is_err());
    }

    // OpenCodeGoParsingTests.entitlementIsNoPlan
    #[test]
    fn entitlement_is_no_plan() {
        let entitlement = br#"{"type":"error","error":{"type":"EntitlementError","message":"OpenCode Go subscription required."}}"#;
        let unauthorized =
            br#"{"type":"error","error":{"type":"AuthError","message":"Unauthorized"}}"#;
        assert_eq!(refusal(403, entitlement), Some(Unavailability::NoPlan));
        assert_eq!(
            refusal(401, unauthorized),
            Some(Unavailability::ApiKeyRefused)
        );
        assert_eq!(refusal(403, b"<html>"), Some(Unavailability::ApiKeyRefused));
        assert_eq!(refusal(429, b""), Some(Unavailability::RateLimited));
        assert_eq!(refusal(200, b""), None);
    }

    // OpenCodeConsoleTests.theConsoleLimitsAreTheKeysThreeWindows
    #[test]
    fn console_limits_are_the_keys_three_windows() {
        let json = r#"{
          "subscriberUserId":"acc_X","product":"go","paymentMethodKind":"card",
          "access":{"startsAt":"2026-09-14T02:01:39.000Z","endsAt":"2026-10-14T02:01:39.000Z",
           "meters":{
            "fiveHour":{"startsAt":"2026-10-01T10:06:17.039Z","resetsAt":"2026-10-01T15:06:17.039Z","limitMicroCents":"1200000000","usedMicroCents":"641286"},
            "week":{"startsAt":"2026-09-28T00:00:00.000Z","resetsAt":"2026-10-05T00:00:00.000Z","limitMicroCents":"3000000000","usedMicroCents":"3000000000"},
            "month":{"resetsAt":"2026-10-14T02:01:39.000Z","limitMicroCents":"6000000000","usedMicroCents":"1283388501"}}}}
        "#;
        let status: ConsoleStatus = serde_json::from_str(json).unwrap();
        let windows = console_windows(&status);
        let ids: Vec<&str> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["rolling", "weekly", "monthly"]);
        assert!((windows[0].used_fraction - 641_286.0 / 1_200_000_000.0).abs() < 1e-12);
        assert_eq!(windows[0].window_seconds, 5 * 3600);
        assert!(windows[0].reports_length);
        assert!(!windows[0].is_exhausted);
        assert!(windows[1].is_exhausted);
        assert_eq!(windows[1].used_fraction, 1.0);
        assert!(windows[2].reports_length);
        assert_eq!(windows[2].window_seconds, 30 * 86_400);
    }

    // OpenCodeConsoleTests.noPlanIsNoWindows
    #[test]
    fn no_plan_is_no_windows() {
        let status: ConsoleStatus = serde_json::from_str(r#"{"product":null}"#).unwrap();
        assert!(console_windows(&status).is_empty());
    }

    // OpenCodeConsoleTests.theWorkspaceListDecodes
    #[test]
    fn workspace_list_decodes() {
        let list: Vec<Workspace> =
            serde_json::from_str(r#"[{"id":"wrk_A","name":"Mine"},{"id":"wrk_B","name":null}]"#)
                .unwrap();
        let ids: Vec<&str> = list.iter().map(|workspace| workspace.id.as_str()).collect();
        assert_eq!(ids, ["wrk_A", "wrk_B"]);
        assert_eq!(list[0].name.as_deref(), Some("Mine"));
        assert_eq!(list[1].name, None);
    }

    use crate::ProviderSettings;
    use pulse_model::AccountKey;
    use pulse_platform::{Env, Http, Response, replay::offline};
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex as StdMutex};

    struct ScriptedHttp {
        replies: StdMutex<VecDeque<Result<Response, Unavailability>>>,
        requests: StdMutex<Vec<Request>>,
    }

    impl ScriptedHttp {
        fn new(replies: Vec<Result<Response, Unavailability>>) -> Self {
            Self {
                replies: StdMutex::new(replies.into()),
                requests: StdMutex::new(Vec::new()),
            }
        }
        fn requests(&self) -> Vec<Request> {
            self.requests
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone()
        }
    }

    #[async_trait::async_trait]
    impl Http for ScriptedHttp {
        async fn send(&self, request: Request) -> Result<Response, Unavailability> {
            self.requests
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(request);
            self.replies
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .pop_front()
                .unwrap_or(Err(Unavailability::Unreachable))
        }
    }

    fn json_reply(status: u16, body: Value) -> Result<Response, Unavailability> {
        Ok(Response {
            status,
            headers: Default::default(),
            body: serde_json::to_vec(&body).unwrap(),
        })
    }

    fn status_only(status: u16) -> Result<Response, Unavailability> {
        Ok(Response {
            status,
            headers: Default::default(),
            body: Vec::new(),
        })
    }

    fn orgs(ids: &[&str]) -> Result<Response, Unavailability> {
        json_reply(
            200,
            Value::Array(
                ids.iter()
                    .map(|id| serde_json::json!({"id": id, "name": null}))
                    .collect(),
            ),
        )
    }

    fn live_status() -> Result<Response, Unavailability> {
        json_reply(
            200,
            serde_json::json!({
                "product": "go",
                "access": {"meters": {
                    "fiveHour": {"limitMicroCents": "100", "usedMicroCents": "50"}
                }}
            }),
        )
    }

    fn no_access_status() -> Result<Response, Unavailability> {
        json_reply(200, serde_json::json!({"product": "go", "access": null}))
    }

    fn no_plan_status() -> Result<Response, Unavailability> {
        json_reply(200, serde_json::json!({"product": null}))
    }

    fn workspace_key(cookie: &str) -> String {
        format!("openCodeGo.workspace.{}", profile_http::fingerprint(cookie))
    }

    fn test_env() -> Env {
        offline(
            PathBuf::from("/home/user"),
            "2026-10-01T12:00:00.000Z".parse().unwrap(),
        )
    }

    async fn fetch_cookie(
        env: &mut Env,
        cookie: Option<&str>,
        replies: Vec<Result<Response, Unavailability>>,
    ) -> (ProviderUsage, Arc<ScriptedHttp>) {
        let http = Arc::new(ScriptedHttp::new(replies));
        env.http = http.clone();
        let settings = ProviderSettings::new();
        let ctx = FetchContext {
            account: AccountKey::primary(ProviderId::OpenCodeGo),
            credential: cookie.map(str::to_owned),
            server_address: None,
            site: None,
            source: UsageSource::BrowserSession,
            settings: &settings,
            env,
        };
        let usage = OpenCodeGo.fetch(ctx).await;
        (usage, http)
    }

    #[tokio::test]
    async fn workspace_cache_switches_and_invalidates_old_entry() {
        let mut env = test_env();
        let key_a = workspace_key("cookie-A");
        let key_b = workspace_key("cookie-B");

        let (usage, http) = fetch_cookie(
            &mut env,
            Some("cookie-A"),
            vec![orgs(&["wrk_A"]), live_status()],
        )
        .await;
        assert_eq!(usage.state, State::Live);
        assert_eq!(http.requests().len(), 2);
        assert_eq!(env.memo.get(&key_a).as_deref(), Some("wrk_A"));

        let (usage, http) = fetch_cookie(
            &mut env,
            Some("cookie-B"),
            vec![orgs(&["wrk_B"]), live_status()],
        )
        .await;
        assert_eq!(usage.state, State::Live);
        assert_eq!(http.requests().len(), 2);
        assert_eq!(env.memo.get(&key_b).as_deref(), Some("wrk_B"));
        assert_eq!(env.memo.get(&key_a), None);

        let (usage, http) = fetch_cookie(&mut env, Some("cookie-B"), vec![live_status()]).await;
        assert_eq!(usage.state, State::Live);
        let requests = http.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests.first().map(|r| r.url.as_str()),
            Some(CONSOLE_STATUS)
        );

        let (usage, http) = fetch_cookie(
            &mut env,
            Some("cookie-A"),
            vec![orgs(&["wrk_A2"]), live_status()],
        )
        .await;
        assert_eq!(usage.state, State::Live);
        let requests = http.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests.first().map(|r| r.url.as_str()), Some(CONSOLE_ORGS));
        assert_eq!(env.memo.get(&key_a).as_deref(), Some("wrk_A2"));
        assert_eq!(env.memo.get(&key_b), None);
    }

    #[tokio::test]
    async fn workspace_cache_failure_keeps_previous_entry() {
        let mut env = test_env();
        let key_a = workspace_key("cookie-A");
        let key_b = workspace_key("cookie-B");

        let (usage, _) = fetch_cookie(
            &mut env,
            Some("cookie-A"),
            vec![orgs(&["wrk_A"]), live_status()],
        )
        .await;
        assert_eq!(usage.state, State::Live);

        let (usage, http) = fetch_cookie(&mut env, None, Vec::new()).await;
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::SessionMissing
            }
        );
        assert!(http.requests().is_empty());
        assert_eq!(env.memo.get(&key_a), None);

        let (usage, http) = fetch_cookie(&mut env, Some("cookie-A"), vec![live_status()]).await;
        assert_eq!(usage.state, State::Live);
        assert_eq!(http.requests().len(), 1);
        assert_eq!(env.memo.get(&key_a).as_deref(), Some("wrk_A"));

        let (usage, http) = fetch_cookie(&mut env, Some("cookie-B"), vec![status_only(401)]).await;
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::SessionExpired
            }
        );
        assert_eq!(http.requests().len(), 1);
        assert_eq!(env.memo.get(&key_b), None);
        assert_cached_only_for_a(&env);
        assert_eq!(env.memo.get(&key_a), None);

        let (usage, http) = fetch_cookie(&mut env, Some("cookie-B"), vec![status_only(401)]).await;
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::SessionExpired
            }
        );
        assert_eq!(http.requests().len(), 1);
        assert_eq!(env.memo.get(&key_b), None);
        assert_cached_only_for_a(&env);

        let (usage, http) = fetch_cookie(&mut env, Some("cookie-A"), vec![live_status()]).await;
        assert_eq!(usage.state, State::Live);
        assert_eq!(http.requests().len(), 1);
        assert_eq!(env.memo.get(&key_a).as_deref(), Some("wrk_A"));
        assert_eq!(env.memo.get(&key_b), None);

        let (usage, http) = fetch_cookie(
            &mut env,
            Some("cookie-B"),
            vec![orgs(&["wrk_B"]), live_status()],
        )
        .await;
        assert_eq!(usage.state, State::Live);
        assert_eq!(http.requests().len(), 2);
        assert_eq!(env.memo.get(&key_b).as_deref(), Some("wrk_B"));
        assert_eq!(env.memo.get(&key_a), None);
    }

    fn assert_cached_only_for_a(env: &pulse_platform::Env) {
        let cache = env.runtime.shared::<ConsoleWorkspaceCache>();
        let cached = |cookie| cache.cached_for(&profile_http::fingerprint(cookie));
        assert_eq!(cached("cookie-A").as_deref(), Some("wrk_A"));
        assert_eq!(cached("cookie-B"), None);
    }

    #[tokio::test]
    async fn workspace_cache_multi_without_go_is_not_cached() {
        let mut env = test_env();
        let key_a = workspace_key("cookie-A");
        let key_b = workspace_key("cookie-B");

        let (usage, _) = fetch_cookie(
            &mut env,
            Some("cookie-A"),
            vec![orgs(&["wrk_A"]), live_status()],
        )
        .await;
        assert_eq!(usage.state, State::Live);

        let replies = || {
            vec![
                orgs(&["wrk_B1", "wrk_B2"]),
                no_access_status(),
                no_access_status(),
                no_plan_status(),
            ]
        };
        let (usage, http) = fetch_cookie(&mut env, Some("cookie-B"), replies()).await;
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoPlan
            }
        );
        assert_eq!(http.requests().len(), 4);
        assert_eq!(env.memo.get(&key_b), None);
        assert_cached_only_for_a(&env);
        assert_eq!(env.memo.get(&key_a), None);

        let (usage, http) = fetch_cookie(&mut env, Some("cookie-B"), replies()).await;
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoPlan
            }
        );
        assert_eq!(http.requests().len(), 4);

        let (usage, http) = fetch_cookie(&mut env, Some("cookie-A"), vec![live_status()]).await;
        assert_eq!(usage.state, State::Live);
        assert_eq!(http.requests().len(), 1);
        assert_eq!(env.memo.get(&key_a).as_deref(), Some("wrk_A"));
        assert_eq!(env.memo.get(&key_b), None);

        let mut fresh = test_env();
        let (usage, _) = fetch_cookie(&mut fresh, Some("cookie-B"), replies()).await;
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoPlan
            }
        );
        assert_eq!(fresh.memo.get(&key_b), None);
    }
}

use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Request;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::time::Duration;
use url::Url;

pub struct OpenDesign;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::OpenDesign,
    display_name: "Open Design",
    billing: Billing::Subscription,
    icon_resource: "opendesign",
    credential: Credential::SessionCookie {
        host: "open-design.ai",
        cookies: &[
            "__Secure-better-auth.session_token",
            "__Secure-better-auth.*",
        ],
    },
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::BrowserSession,
        UsageSource::DesktopApp,
    ],
    sites: &[],
    setup_slug: "open-design",
    discovery_paths: &[".amr", "/Applications/Open Design.app"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const DEFAULT_API: &str = "https://amr-api.open-design.ai";
const COOKIE_NAMES: &[&str] = &[
    "__Secure-better-auth.session_token",
    "__Secure-better-auth.*",
];

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

fn matches_cookie(name: &str, pattern: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => {
            !prefix.is_empty() && name.starts_with(prefix) && name.len() > prefix.len()
        }
        None => name == pattern,
    }
}

fn keep_cookie(header: &str, names: &[&str]) -> Option<String> {
    let first = names.first()?;
    let required: Vec<&str> = first.split('|').collect();
    let patterns: Vec<&str> = names.iter().flat_map(|name| name.split('|')).collect();
    let mut seen = HashSet::new();
    let mut pairs = Vec::new();
    for part in header.split(';') {
        let trimmed = part.trim_matches([' ', '\t']);
        let Some((name, value)) = trimmed.split_once('=') else {
            continue;
        };
        if value.is_empty() || !patterns.iter().any(|pattern| matches_cookie(name, pattern)) {
            continue;
        }
        if seen.insert(name) {
            pairs.push((name, value));
        }
    }
    if !pairs
        .iter()
        .any(|(name, _)| required.iter().any(|pattern| matches_cookie(name, pattern)))
    {
        return None;
    }
    Some(
        pairs
            .into_iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; "),
    )
}

fn is_open_design(url: &Url) -> bool {
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    host == "open-design.ai" || host.ends_with(".open-design.ai")
}

#[derive(Clone)]
struct Login {
    control_key: String,
    api: String,
}

fn saved_login(files: &dyn pulse_platform::Files, home: &std::path::Path) -> Option<Login> {
    let data = files.read(&home.join(".amr/config.json"))?;
    let root: Value = serde_json::from_slice(&data).ok()?;
    let root = root.as_object()?;
    let profiles = root.get("profiles")?.as_object()?;
    let stored = profiles.get("prod")?.as_object()?;
    if let Some(pending) = stored.get("pendingLogin") {
        if !pending.is_null() {
            return None;
        }
    }
    let key = stored
        .get("controlKey")?
        .as_str()?
        .trim()
        .to_owned();
    if key.is_empty() {
        return None;
    }
    let api = match stored.get("apiUrl").and_then(Value::as_str).map(str::trim) {
        Some(text) if !text.is_empty() => {
            let url = Url::parse(text).ok()?;
            if !is_open_design(&url) {
                return None;
            }
            url.as_str().trim_end_matches('/').to_owned()
        }
        _ => DEFAULT_API.to_owned(),
    };
    Some(Login {
        control_key: key,
        api,
    })
}

#[derive(Clone)]
enum CredentialKind {
    Session(String),
    App(Login),
}

struct Access {
    kind: CredentialKind,
}

impl Access {
    fn session(cookie: String) -> Self {
        Self {
            kind: CredentialKind::Session(cookie),
        }
    }
    fn app(login: Login) -> Self {
        Self {
            kind: CredentialKind::App(login),
        }
    }
    fn api(&self) -> &str {
        match &self.kind {
            CredentialKind::Session(_) => DEFAULT_API,
            CredentialKind::App(login) => &login.api,
        }
    }
    fn refused(&self) -> Unavailability {
        match self.kind {
            CredentialKind::Session(_) => Unavailability::SessionExpired,
            CredentialKind::App(_) => Unavailability::LocalLoginExpired,
        }
    }
    fn routes(&self) -> &'static [&'static str] {
        match self.kind {
            CredentialKind::Session(_) => &["coding-plan-usage", "snapshot"],
            CredentialKind::App(_) => &["funding-check", "coding-plan-usage", "snapshot"],
        }
    }
    fn request(&self, url: &str, workspace: Option<&str>) -> Request {
        let mut request = match &self.kind {
            CredentialKind::Session(cookies) => {
                let mut request = Request::get(url);
                request
                    .headers
                    .insert("Cookie".into(), cookies.clone());
                request
                    .headers
                    .insert("Accept".into(), "application/json".into());
                request
                    .headers
                    .insert("Origin".into(), "https://open-design.ai".into());
                request.headers.insert(
                    "Referer".into(),
                    "https://open-design.ai/cloud/dashboard".into(),
                );
                request
            }
            CredentialKind::App(login) => profile_http::bearer(url, &login.control_key),
        };
        if let Some(workspace) = workspace {
            request
                .headers
                .insert("x-vela-workspace-id".into(), workspace.into());
        }
        request.timeout = Duration::from_secs(15);
        request
    }
}

fn path_segment(raw: &str) -> String {
    let mut out = String::new();
    for byte in raw.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || b"-._~!$&'()*+,;=:@".contains(&byte);
        if keep {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn billing_url(api: &str, workspace: &str, name: &str) -> String {
    format!(
        "{}/api/v1/workspaces/{}/billing/{name}",
        api.trim_end_matches('/'),
        path_segment(workspace)
    )
}

fn personal_workspace(data: &[u8]) -> Option<String> {
    let root: Value = serde_json::from_slice(data).ok()?;
    let items = root.get("items")?.as_array()?;
    let personal: Vec<&Map<String, Value>> = items
        .iter()
        .filter_map(Value::as_object)
        .filter(|item| item.get("workspaceType").and_then(Value::as_str) == Some("personal"))
        .collect();
    let chosen = personal
        .iter()
        .copied()
        .find(|item| item.get("isDefault").and_then(Value::as_bool) == Some(true))
        .or_else(|| personal.first().copied())?;
    chosen
        .get("workspaceId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

fn credits(value: Option<&Value>) -> Option<f64> {
    let figure = match value? {
        Value::String(text) => text.trim_matches([' ', '\t']).parse::<f64>().ok()?,
        Value::Number(number) => number.as_f64()?,
        _ => return None,
    };
    (figure.is_finite() && figure >= 0.0).then_some(figure)
}

fn tier(value: Option<&Value>) -> Option<String> {
    let trimmed = value?.as_str()?.trim_matches([' ', '\t']);
    let mut chars = trimmed.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().collect::<String>() + chars.as_str())
}

fn has_money(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .and_then(|text| text.trim_matches([' ', '\t']).parse::<f64>().ok())
        .is_some_and(f64::is_finite)
}

fn profile_date(text: Option<&str>) -> Option<Instant> {
    let text = text?;
    if text.is_empty() {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&chrono::Utc))
}

fn object_array<'a>(value: Option<&'a Value>) -> Vec<&'a Map<String, Value>> {
    let Some(array) = value.and_then(Value::as_array) else {
        return vec![];
    };
    let mut objects = Vec::with_capacity(array.len());
    for item in array {
        let Some(object) = item.as_object() else {
            return vec![];
        };
        objects.push(object);
    }
    objects
}

fn duration_seconds(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Some(integer)
            } else {
                let float = number.as_f64()?;
                float.is_finite().then_some(float.trunc() as i64)
            }
        }
        _ => None,
    }
}

fn kind_for(seconds: i64) -> Option<Kind> {
    match seconds {
        18_000 => Some(Kind::FiveHour),
        86_400 => Some(Kind::Daily),
        604_800 => Some(Kind::Weekly),
        2_419_200..=2_678_400 => Some(Kind::Monthly),
        _ => None,
    }
}

fn coding_plan_reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(root) = serde_json::from_slice::<Value>(data) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(root) = root.as_object() else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let plan = root
        .get("codingPlan")
        .and_then(Value::as_object)
        .unwrap_or(root);
    let mut windows = Vec::new();
    for window in object_array(plan.get("windows")) {
        let remaining = credits(window.get("remainingCredits"));
        let Some(limit) = credits(window.get("limitCredits")).filter(|limit| *limit > 0.0) else {
            continue;
        };
        let Some(used) = credits(window.get("usedCredits"))
            .or_else(|| remaining.map(|value| (limit - value.min(limit)).max(0.0)))
        else {
            continue;
        };
        let Some(seconds) = duration_seconds(window.get("durationSeconds"))
            .and_then(|duration| UsageWindow::length(duration, 1))
        else {
            continue;
        };
        let Some(kind) = kind_for(seconds) else {
            continue;
        };
        let policy = window
            .get("policyId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{seconds}s"));
        let mut usage_window = UsageWindow::new(
            format!("openDesign.codingPlan.{policy}"),
            kind,
            (used / limit).min(1.0),
            seconds,
            profile_date(window.get("resetsAt").and_then(Value::as_str)),
        );
        usage_window.is_exhausted = remaining.map_or(used >= limit, |value| value <= 0.0);
        windows.push(usage_window);
    }
    windows.sort_by_key(|window| window.window_seconds);
    let balance = has_money(root.get("balanceUsd"));
    if windows.is_empty() && !balance {
        return unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = tier(plan.get("tier"));
    usage.has_balance = balance;
    usage
}

fn snapshot_reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(root) = serde_json::from_slice::<Value>(data) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(root) = root.as_object() else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let mut windows = Vec::new();
    for window in object_array(root.get("designPlanWindows")) {
        let Some(limit) = credits(window.get("limitCredits")).filter(|limit| *limit > 0.0) else {
            continue;
        };
        let Some(remaining) = credits(window.get("remainingCredits")) else {
            continue;
        };
        let shape = match window.get("kind").and_then(Value::as_str) {
            Some("5h") => Some(("openDesign.fiveHour", Kind::FiveHour, 18_000)),
            Some("7d") => Some(("openDesign.weekly", Kind::Weekly, 604_800)),
            _ => None,
        };
        let Some((id, kind, seconds)) = shape else {
            continue;
        };
        let used = (limit - remaining.min(limit)).max(0.0);
        let mut usage_window = UsageWindow::new(
            id,
            kind,
            used / limit,
            seconds,
            profile_date(window.get("resetsAt").and_then(Value::as_str)),
        );
        usage_window.is_exhausted = remaining <= 0.0;
        windows.push(usage_window);
    }
    windows.sort_by_key(|window| window.window_seconds);
    let billing = root.get("billing").and_then(Value::as_object);
    let plan = tier(billing.and_then(|billing| billing.get("planId")));
    let balance = has_money(
        root.get("wallet")
            .and_then(Value::as_object)
            .and_then(|wallet| wallet.get("balanceUsd")),
    );
    if windows.is_empty() && !balance {
        return unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    usage.has_balance = balance;
    usage
}

async fn http_data(
    ctx: &FetchContext<'_>,
    request: Request,
    refused: Unavailability,
) -> Result<Vec<u8>, Unavailability> {
    match ctx.env.http.send(request).await {
        Ok(reply) => profile_http::classify(reply, refused),
        Err(_) => Err(Unavailability::Unreachable),
    }
}

async fn read(credential: &Access, ctx: &FetchContext<'_>) -> ProviderUsage {
    let workspace_url = format!(
        "{}/api/v1/workspaces",
        credential.api().trim_end_matches('/')
    );
    let body = match http_data(
        ctx,
        credential.request(&workspace_url, None),
        credential.refused(),
    )
    .await
    {
        Ok(data) => data,
        Err(reason) => return unavailable(ctx.account.clone(), reason),
    };
    let Some(workspace) = personal_workspace(&body) else {
        return unavailable(ctx.account.clone(), Unavailability::NoPlan);
    };

    let mut fallback: Option<ProviderUsage> = None;
    let mut last_reason = Unavailability::NoLimitsReported;
    let mut refusals = 0usize;
    let routes = credential.routes();
    let refused = credential.refused();
    for route in routes {
        let url = billing_url(credential.api(), &workspace, route);
        let request = credential.request(&url, Some(&workspace));
        match http_data(ctx, request, refused).await {
            Err(reason) if reason == refused => refusals += 1,
            Err(reason) => last_reason = reason,
            Ok(data) => {
                let now = ctx.env.clock.now();
                let usage = if *route == "snapshot" {
                    snapshot_reading(&data, ctx.account.clone(), now)
                } else {
                    coding_plan_reading(&data, ctx.account.clone(), now)
                };
                if !matches!(usage.state, State::Live) {
                    continue;
                }
                if !usage.windows.is_empty() {
                    return usage;
                }
                if fallback.is_none() {
                    fallback = Some(usage);
                }
            }
        }
    }
    if let Some(usage) = fallback {
        return usage;
    }
    let reason = if refusals == routes.len() {
        Unavailability::NoPlan
    } else {
        last_reason
    };
    unavailable(ctx.account.clone(), reason)
}

#[async_trait]
impl UsageProvider for OpenDesign {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let cookies = ctx
            .trimmed_credential()
            .and_then(|header| keep_cookie(header, COOKIE_NAMES));
        let saved = saved_login(ctx.env.files.as_ref(), ctx.env.paths.home());
        match ctx.source {
            UsageSource::BrowserSession => {
                let Some(cookies) = cookies else {
                    return unavailable(ctx.account, Unavailability::SessionMissing);
                };
                return read(&Access::session(cookies), &ctx).await;
            }
            UsageSource::DesktopApp => {
                let Some(saved) = saved else {
                    return unavailable(ctx.account, Unavailability::LocalLoginMissing);
                };
                return read(&Access::app(saved), &ctx).await;
            }
            _ => {}
        }
        if let Some(cookies) = cookies {
            let usage = read(&Access::session(cookies), &ctx).await;
            if matches!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::SessionExpired
                }
            ) {
                if let Some(saved) = saved {
                    return read(&Access::app(saved), &ctx).await;
                }
            }
            return usage;
        }
        if let Some(saved) = saved {
            return read(&Access::app(saved), &ctx).await;
        }
        unavailable(ctx.account, Unavailability::SessionMissing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;

    const SNAPSHOT: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/opendesign-billing-snapshot.json");
    const GO: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/opendesign-funding-check-go.json");
    const WORKSPACES: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/opendesign-workspaces.json");

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::OpenDesign)
    }

    // OpenDesignTests.snapshot
    #[test]
    fn snapshot_windows() {
        let now = DateTime::from_timestamp(1_762_848_000, 0).unwrap_or_default();
        let usage = snapshot_reading(SNAPSHOT.as_bytes(), account(), now);
        assert_eq!(usage.state, State::Live);
        let ids: Vec<&str> = usage.windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["openDesign.fiveHour", "openDesign.weekly"]);
        let five = &usage.windows[0];
        assert_eq!(five.kind, Kind::FiveHour);
        assert_eq!(five.window_seconds, 18_000);
        assert!((five.used_fraction - 1.0).abs() < 1e-9);
        assert!(five.is_exhausted);
        assert_eq!(
            five.resets_at,
            DateTime::parse_from_rfc3339("2026-11-11T12:00:00Z")
                .ok()
                .map(|d| d.to_utc())
        );
        let weekly = &usage.windows[1];
        assert_eq!(weekly.kind, Kind::Weekly);
        assert_eq!(weekly.window_seconds, 604_800);
        assert!((weekly.used_fraction - 0.55).abs() < 0.000_1);
        assert!(!weekly.is_exhausted);
        assert_eq!(usage.plan.as_deref(), Some("Plus"));
        assert!(usage.has_balance);
    }

    // OpenDesignTests.codingPlan
    #[test]
    fn coding_plan_windows() {
        let now = DateTime::from_timestamp(1_762_848_000, 0).unwrap_or_default();
        let usage = coding_plan_reading(GO.as_bytes(), account(), now);
        assert_eq!(usage.state, State::Live);
        let ids: Vec<&str> = usage.windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(
            ids,
            ["openDesign.codingPlan.go-5h", "openDesign.codingPlan.go-7d"]
        );
        let five = &usage.windows[0];
        assert_eq!(five.kind, Kind::FiveHour);
        assert_eq!(five.used_fraction, 1.0);
        assert!(five.is_exhausted);
        let weekly = &usage.windows[1];
        assert_eq!(weekly.kind, Kind::Weekly);
        assert!((weekly.used_fraction - 0.55).abs() < 0.000_1);
        assert!(!weekly.is_exhausted);
        assert_eq!(usage.plan.as_deref(), Some("Go"));
        assert!(usage.has_balance);
    }

    // OpenDesignTests.consoleCodingPlanUsage
    #[test]
    fn console_coding_plan_usage() {
        let reply = r#"{"eligible":true,"tier":"go","windows":[
          {"policyId":"go-7d","durationSeconds":604800,"remainingCredits":"45","limitCredits":"100","resetsAt":"2026-11-15T00:00:00Z"},
          {"policyId":"go-5h","durationSeconds":18000,"remainingCredits":"20","limitCredits":"20","resetsAt":"2026-11-11T12:00:00Z"}
        ]}"#;
        let now = DateTime::from_timestamp(1_762_848_000, 0).unwrap_or_default();
        let usage = coding_plan_reading(reply.as_bytes(), account(), now);
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("Go"));
        let kinds: Vec<Kind> = usage.windows.iter().map(|w| w.kind).collect();
        assert_eq!(kinds, [Kind::FiveHour, Kind::Weekly]);
        assert_eq!(usage.windows[0].used_fraction, 0.0);
        assert!((usage.windows[1].used_fraction - 0.55).abs() < 0.000_1);
        assert!(!usage.has_balance);
    }

    // OpenDesignTests.codingPlanOddLength
    #[test]
    fn coding_plan_odd_length() {
        let reply = r#"{"codingPlan":{"tier":"plus","windows":[
          {"policyId":"x","durationSeconds":5400,"usedCredits":"1","remainingCredits":"1","limitCredits":"2"},
          {"policyId":"y","durationSeconds":604800,"usedCredits":"1","remainingCredits":"0","limitCredits":"0"}
        ]}}"#;
        let now = DateTime::from_timestamp(1_762_848_000, 0).unwrap_or_default();
        let usage = coding_plan_reading(reply.as_bytes(), account(), now);
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // OpenDesignTests.unusableWindows
    #[test]
    fn unusable_windows() {
        let reply = r#"{"billing":{"planId":null},"designPlanWindows":[
          {"kind":"5h","remainingCredits":"0","limitCredits":"0"},
          {"kind":"30d","remainingCredits":"1","limitCredits":"2"},
          {"kind":"7d","limitCredits":"100"}
        ]}"#;
        let now = DateTime::from_timestamp(1_762_848_000, 0).unwrap_or_default();
        let usage = snapshot_reading(reply.as_bytes(), account(), now);
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // OpenDesignTests.walletOnly
    #[test]
    fn wallet_only() {
        let reply = r#"{"billing":{"planId":"go"},"wallet":{"balanceUsd":"3.00"}}"#;
        let now = DateTime::from_timestamp(1_762_848_000, 0).unwrap_or_default();
        let usage = snapshot_reading(reply.as_bytes(), account(), now);
        assert_eq!(usage.state, State::Live);
        assert!(usage.windows.is_empty());
        assert_eq!(usage.plan.as_deref(), Some("Go"));
        assert!(usage.has_balance);
    }

    // OpenDesignTests.unreadable
    #[test]
    fn unreadable() {
        let now = DateTime::from_timestamp(1_762_848_000, 0).unwrap_or_default();
        let usage = snapshot_reading(b"<html>", account(), now);
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::UnreadableReply
            }
        );
    }

    // OpenDesignTests.workspace
    #[test]
    fn workspace_choice() {
        assert_eq!(
            personal_workspace(WORKSPACES.as_bytes()).as_deref(),
            Some("ws-personal-1")
        );
        let no_default = br#"{"items":[{"workspaceId":"t","workspaceType":"team"},{"workspaceId":"p","workspaceType":"personal"}]}"#;
        assert_eq!(personal_workspace(no_default).as_deref(), Some("p"));
        let team_only = br#"{"items":[{"workspaceId":"t","workspaceType":"team","isDefault":true}]}"#;
        assert_eq!(personal_workspace(team_only), None);
        assert_eq!(personal_workspace(b"{}"), None);
    }

    // OpenDesignTests.credentials
    #[test]
    fn credentials_and_urls() {
        let cookie = Access::session("__Secure-better-auth.session_token=abc".into());
        let url = billing_url(cookie.api(), "ws 1", "coding-plan-usage");
        assert_eq!(
            url,
            "https://amr-api.open-design.ai/api/v1/workspaces/ws%201/billing/coding-plan-usage"
        );
        let by_cookie = cookie.request(&url, Some("ws 1"));
        assert_eq!(
            by_cookie.header("Cookie"),
            Some("__Secure-better-auth.session_token=abc")
        );
        assert_eq!(by_cookie.header("Authorization"), None);
        assert_eq!(by_cookie.header("x-vela-workspace-id"), Some("ws 1"));
        assert_eq!(cookie.routes(), ["coding-plan-usage", "snapshot"]);
        assert_eq!(cookie.refused(), Unavailability::SessionExpired);

        let app = Access::app(Login {
            control_key: "ck".into(),
            api: DEFAULT_API.into(),
        });
        let by_key = app.request(&url, Some("ws 1"));
        assert_eq!(by_key.header("Authorization"), Some("Bearer ck"));
        assert_eq!(by_key.header("Cookie"), None);
        assert_eq!(app.routes().first(), Some(&"funding-check"));
        assert_eq!(app.refused(), Unavailability::LocalLoginExpired);
    }

    // OpenDesignTests.cookieFilter
    #[test]
    fn cookie_filter() {
        let kept = keep_cookie(
            "_ga=1; __Secure-better-auth.session_token=t; __Secure-better-auth.session_data=d; other=x",
            COOKIE_NAMES,
        );
        let kept = kept.unwrap_or_default();
        assert!(kept.contains("__Secure-better-auth.session_token=t"));
        assert!(kept.contains("__Secure-better-auth.session_data=d"));
        assert!(!kept.contains("_ga"));
        assert!(!kept.contains("other"));
        assert_eq!(
            keep_cookie("__Secure-better-auth.session_data=d", COOKIE_NAMES),
            None
        );
    }

    // OpenDesignTests.savedLogin
    #[test]
    fn saved_login_parsing() {
        let root = tempdir();
        let files = test_files(&root, r#"{"profiles":{"prod":{"controlKey":" ck_live ","apiUrl":"https://amr-api.open-design.ai","runtimeKey":"rk"},"test":{"controlKey":"ck_test"}}}"#);
        let login = saved_login(&files, &root).unwrap_or(Login { control_key: String::new(), api: String::new() });
        assert_eq!(login.control_key, "ck_live");
        assert_eq!(login.api, "https://amr-api.open-design.ai");
    }

    // OpenDesignTests.defaultAddress
    #[test]
    fn default_address() {
        let root = tempdir();
        let files = test_files(&root, r#"{"profiles":{"prod":{"controlKey":"ck"}}}"#);
        assert_eq!(
            saved_login(&files, &root).map(|login| login.api),
            Some(DEFAULT_API.to_owned())
        );
    }

    // OpenDesignTests.foreignAddress
    #[test]
    fn foreign_addresses() {
        for address in [
            "http://amr-api.open-design.ai",
            "https://example.com",
            "https://open-design.ai.example.com",
            "https://user:pass@amr-api.open-design.ai",
        ] {
            let root = tempdir();
            let files = test_files(
                &root,
                &format!(r#"{{"profiles":{{"prod":{{"controlKey":"ck","apiUrl":"{address}"}}}}}}"#),
            );
            assert_eq!(saved_login(&files, &root).is_none(), true, "{address}");
        }
    }

    // OpenDesignTests.missingLogin
    #[test]
    fn missing_logins() {
        let root = tempdir();
        for text in [
            r#"{"profiles":{"prod":{"controlKey":"ck","pendingLogin":{"id":"x"}}}}"#,
            r#"{"profiles":{"prod":{"controlKey":"  "}}}"#,
        ] {
            let files = test_files(&root, text);
            assert!(saved_login(&files, &root).is_none());
        }
        let missing = root.join("nowhere");
        let files = pulse_platform::replay::MemoryFiles::default();
        assert!(saved_login(&files, &missing).is_none());
    }

    fn tempdir() -> std::path::PathBuf {
        std::path::PathBuf::from("/home/user")
    }

    fn test_files(
        home: &std::path::Path,
        text: &str,
    ) -> pulse_platform::replay::MemoryFiles {
        let mut files = pulse_platform::replay::MemoryFiles::default();
        files.0.insert(
            home.join(".amr/config.json"),
            (text.as_bytes().to_vec(), Instant::UNIX_EPOCH),
        );
        files
    }
}

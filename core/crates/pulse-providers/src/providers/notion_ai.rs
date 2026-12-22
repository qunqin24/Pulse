use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::TimeDelta;
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::time::Duration;

pub struct NotionAI;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::NotionAI,
    display_name: "Notion AI",
    billing: Billing::Subscription,
    icon_resource: "notion",
    credential: Credential::SessionCookie {
        host: "notion.com",
        cookies: &["token_v2"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "notion-ai",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const BASE: &str = "https://app.notion.com";

fn trim_swift_whitespace(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() && c != '\n' && c != '\r')
}

/// `ProviderProfile.keep` for `token_v2`.
fn keep_token_v2(header: &str) -> Option<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut kept = Vec::new();
    for part in header.split(';') {
        let trimmed = trim_swift_whitespace(part);
        let Some((name, value)) = trimmed.split_once('=') else {
            continue;
        };
        if name == "token_v2" && !value.is_empty() && seen.insert(name.to_owned()) {
            kept.push(format!("{name}={value}"));
        }
    }
    (!kept.is_empty()).then(|| kept.join("; "))
}

fn post_request(method: &str, body: Vec<u8>, cookie: &str) -> Request {
    let mut request = Request::get(format!("{BASE}/api/v3/{method}"));
    request.method = "POST".into();
    request.body = Some(body);
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request.headers.insert("Origin".into(), BASE.into());
    request.headers.insert("Referer".into(), format!("{BASE}/"));
    request.headers.insert("Cookie".into(), cookie.into());
    request
}

async fn post(
    ctx: &FetchContext<'_>,
    method: &str,
    body: Vec<u8>,
    cookie: &str,
) -> Result<Vec<u8>, Unavailability> {
    let reply = match ctx.env.http.send(post_request(method, body, cookie)).await {
        Ok(reply) => reply,
        Err(_) => return Err(Unavailability::Unreachable),
    };
    if (300..400).contains(&reply.status) {
        return Err(Unavailability::SessionExpired);
    }
    profile_http::classify(reply, Unavailability::SessionExpired)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Workspace {
    id: String,
    subscription_tier: Option<String>,
}

impl Workspace {
    fn has_allowance(&self) -> bool {
        self.subscription_tier.as_deref().is_some_and(|tier| {
            let lowered = tier.to_lowercase();
            lowered == "business" || lowered == "enterprise"
        })
    }

    fn tier(&self) -> Option<String> {
        let raw = trim_swift_whitespace(self.subscription_tier.as_deref()?);
        if raw.is_empty() {
            return None;
        }
        let mut characters = raw.chars();
        let first = characters.next()?;
        let mut tier: String = first.to_uppercase().collect();
        tier.push_str(characters.as_str());
        Some(tier)
    }
}

fn record(raw: &Value) -> Option<&Map<String, Value>> {
    let outer = raw.as_object()?;
    let Some(value) = outer.get("value").and_then(Value::as_object) else {
        return Some(outer);
    };
    Some(
        value
            .get("value")
            .and_then(Value::as_object)
            .unwrap_or(value),
    )
}

fn workspaces_from(data: &[u8]) -> Option<Vec<Workspace>> {
    let root = match serde_json::from_slice::<Value>(data).ok()? {
        Value::Object(root) => root,
        _ => return None,
    };
    let mut identified = Vec::new();
    for key in root.keys() {
        let Some(users) = root
            .get(key)
            .and_then(Value::as_object)
            .and_then(|container| container.get("notion_user"))
            .and_then(Value::as_object)
        else {
            continue;
        };
        let Some(fields) = users.get(key).and_then(record) else {
            continue;
        };
        if fields.get("id").and_then(Value::as_str) == Some(key.as_str()) {
            identified.push(key.clone());
        }
    }
    let user_id = if identified.len() == 1 {
        identified.into_iter().next()?
    } else if identified.is_empty() && root.len() == 1 {
        root.keys().next()?.clone()
    } else {
        return None;
    };
    let container = root.get(&user_id).and_then(Value::as_object)?;
    let spaces = container.get("space").and_then(Value::as_object);
    let mut keys: Vec<String> = spaces
        .map(|spaces| spaces.keys().cloned().collect())
        .unwrap_or_default();
    keys.sort();
    let mut out = Vec::new();
    for key in keys {
        let Some(fields) = spaces.and_then(|spaces| spaces.get(&key)).and_then(record) else {
            continue;
        };
        let id = fields
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| key.clone());
        let subscription_tier = fields
            .get("subscription_tier")
            .and_then(Value::as_str)
            .map(str::to_owned);
        out.push(Workspace {
            id,
            subscription_tier,
        });
    }
    Some(out)
}

fn choose(workspaces: &[Workspace]) -> Option<Workspace> {
    workspaces
        .iter()
        .find(|workspace| workspace.has_allowance())
        .or_else(|| workspaces.first())
        .cloned()
}

#[derive(Deserialize)]
struct Reply {
    status: Option<String>,
    window: Option<Rolling>,
    #[serde(rename = "resetsInSeconds")]
    resets_in_seconds: Option<f64>,
    #[serde(rename = "billingPeriodWindow")]
    billing_period_window: Option<BillingWindow>,
}

#[derive(Deserialize)]
struct Rolling {
    window: Option<String>,
    used: Option<f64>,
    limit: Option<f64>,
}

#[derive(Deserialize)]
struct BillingWindow {
    used: Option<f64>,
    limit: Option<f64>,
    #[serde(rename = "periodEndMs")]
    period_end_ms: Option<f64>,
}

fn fraction(used: Option<f64>, limit: Option<f64>) -> Option<f64> {
    let used = used?;
    let limit = limit?;
    if !used.is_finite() || !limit.is_finite() || used < 0.0 || limit <= 0.0 {
        return None;
    }
    Some(used / limit)
}

fn add_seconds(now: Instant, seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    let duration = Duration::try_from_secs_f64(seconds).ok()?;
    let delta = TimeDelta::from_std(duration).ok()?;
    now.checked_add_signed(delta)
}

fn date_from_ms(milliseconds: f64) -> Option<Instant> {
    if !milliseconds.is_finite() || milliseconds <= 0.0 {
        return None;
    }
    let rounded = milliseconds.round();
    if !rounded.is_finite() || rounded < i64::MIN as f64 || rounded > i64::MAX as f64 {
        return None;
    }
    Instant::from_timestamp_millis(rounded as i64)
}

fn length(token: Option<&str>) -> (Kind, i64, bool) {
    let default = (Kind::Credits, 86_400, false);
    let Some(raw) = token else {
        return default;
    };
    let raw = trim_swift_whitespace(raw).to_lowercase();
    let Some(unit) = raw.chars().last() else {
        return default;
    };
    let Some(prefix) = raw.strip_suffix(unit) else {
        return default;
    };
    let Ok(value) = prefix.parse::<i64>() else {
        return default;
    };
    if value <= 0 {
        return default;
    }
    let unit_seconds = match unit {
        'm' => 60,
        'h' => 3_600,
        'd' => 86_400,
        'w' => 7 * 86_400,
        _ => return default,
    };
    let Some(seconds) = value.checked_mul(unit_seconds) else {
        return default;
    };
    let kind = match seconds {
        18_000 => Kind::FiveHour,
        86_400 => Kind::Daily,
        604_800 => Kind::Weekly,
        _ => Kind::Other { seconds },
    };
    (kind, seconds, true)
}

fn reading(
    data: &[u8],
    plan: Option<&str>,
    account: AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    let reply: Reply = serde_json::from_slice(data).map_err(|_| Unavailability::UnreadableReply)?;
    if reply
        .status
        .as_deref()
        .is_some_and(|status| status.to_lowercase() == "not_applicable")
    {
        return Err(Unavailability::NoPlan);
    }
    if reply.window.is_none() && reply.billing_period_window.is_none() {
        return Err(Unavailability::UnreadableReply);
    }
    let mut windows = Vec::new();
    if let Some(rolling) = &reply.window {
        if let Some(used) = fraction(rolling.used, rolling.limit) {
            let reset = reply
                .resets_in_seconds
                .and_then(|seconds| add_seconds(now, seconds));
            let (kind, seconds, stated) = length(rolling.window.as_deref());
            let mut window = UsageWindow::new("notion.rolling", kind, used, seconds, reset);
            window.reports_length = stated;
            window.is_exhausted = used >= 1.0;
            windows.push(window);
        }
    }
    if let Some(billing) = &reply.billing_period_window {
        if let Some(used) = fraction(billing.used, billing.limit) {
            let reset = billing.period_end_ms.and_then(date_from_ms);
            let mut window =
                UsageWindow::new("notion.billing", Kind::Monthly, used, 30 * 86_400, reset);
            window.reports_length = false;
            window.is_exhausted = used >= 1.0;
            windows.push(window);
        }
    }
    if windows.is_empty() {
        return Err(Unavailability::NoLimitsReported);
    }
    windows.sort_by_key(|window| window.window_seconds);
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan.map(str::to_owned);
    Ok(usage)
}

#[async_trait]
impl UsageProvider for NotionAI {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        use Unavailability::*;
        let Some(cookie) = ctx.trimmed_credential().and_then(keep_token_v2) else {
            return ProviderUsage::unavailable(ctx.account, SessionMissing);
        };
        let data = match post(&ctx, "getSpaces", b"{}".to_vec(), &cookie).await {
            Ok(data) => data,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let Some(spaces) = workspaces_from(&data) else {
            return ProviderUsage::unavailable(ctx.account, UnreadableReply);
        };
        let Some(workspace) = choose(&spaces) else {
            return ProviderUsage::unavailable(ctx.account, NoPlan);
        };
        let Ok(body) = serde_json::to_vec(&serde_json::json!({"spaceId": workspace.id})) else {
            return ProviderUsage::unavailable(ctx.account, UnreadableReply);
        };
        let data = match post(&ctx, "getCreditRateLimitStatus", body, &cookie).await {
            Ok(data) => data,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let result = reading(
            &data,
            workspace.tier().as_deref(),
            ctx.account.clone(),
            ctx.env.clock.now(),
        );
        result.unwrap_or_else(|reason| ProviderUsage::unavailable(ctx.account, reason))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;

    const SPACES: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/notion-ai-spaces.json");
    const RATE_LIMIT: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/notion-ai-rate-limit.json");

    fn fixed_now() -> Instant {
        DateTime::from_timestamp(1_785_600_000, 0).unwrap_or_default()
    }

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::NotionAI)
    }

    // NotionAITests.windows
    #[test]
    fn rolling_and_billing_windows() {
        let usage = reading(
            RATE_LIMIT.as_bytes(),
            Some("Business"),
            account(),
            fixed_now(),
        )
        .unwrap_or_else(|reason| ProviderUsage::unavailable(account(), reason));
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == account());
        assert_eq!(usage.plan.as_deref(), Some("Business"));
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|window| window.id.as_str())
                .collect::<Vec<_>>(),
            ["notion.rolling", "notion.billing"]
        );
        let rolling = &usage.windows[0];
        assert_eq!(rolling.kind, Kind::Other { seconds: 6 * 3_600 });
        assert!((rolling.used_fraction - 0.425).abs() < 1e-12);
        assert!(rolling.reports_length);
        assert_eq!(rolling.resets_at, add_seconds(fixed_now(), 12_600.0));
        let billing = &usage.windows[1];
        assert_eq!(billing.kind, Kind::Monthly);
        assert!((billing.used_fraction - 0.18).abs() < 1e-12);
        assert!(!billing.reports_length);
        assert_eq!(billing.resets_at, Instant::from_timestamp(1_788_000_000, 0));
    }

    // NotionAITests.workspace
    #[test]
    fn chooses_workspace_with_allowance() {
        let spaces = workspaces_from(SPACES.as_bytes()).unwrap_or_default();
        assert_eq!(spaces.len(), 2);
        let chosen = choose(&spaces).expect("workspace");
        assert_eq!(chosen.id, "11111111-2222-3333-4444-555555555555");
        assert_eq!(chosen.tier().as_deref(), Some("Business"));
    }

    // NotionAITests.fallbackWorkspace
    #[test]
    fn falls_back_to_first_workspace() {
        let free = Workspace {
            id: "a".into(),
            subscription_tier: Some("free".into()),
        };
        let plus = Workspace {
            id: "b".into(),
            subscription_tier: Some("plus".into()),
        };
        assert_eq!(choose(&[free.clone(), plus]), Some(free));
        assert_eq!(choose(&[]), None);
    }

    // NotionAITests.twoUsers
    #[test]
    fn two_users_are_refused() {
        let json = r#"{"a":{"notion_user":{"a":{"value":{"id":"a"}}}},"b":{"notion_user":{"b":{"value":{"id":"b"}}}}}"#;
        assert_eq!(workspaces_from(json.as_bytes()), None);
        assert_eq!(workspaces_from(b"[]"), None);
    }

    // NotionAITests.legacySpaces
    #[test]
    fn legacy_spaces_read() {
        let json =
            r#"{"u":{"space":{"s":{"value":{"name":"Acme","subscription_tier":"enterprise"}}}}}"#;
        let spaces = workspaces_from(json.as_bytes()).expect("spaces");
        assert_eq!(
            spaces,
            [Workspace {
                id: "s".into(),
                subscription_tier: Some("enterprise".into()),
            }]
        );
    }

    // NotionAITests.notApplicable
    #[test]
    fn not_applicable_is_no_plan() {
        assert_eq!(
            reading(
                br#"{"status":"not_applicable"}"#,
                None,
                account(),
                fixed_now()
            )
            .err(),
            Some(Unavailability::NoPlan)
        );
    }

    // NotionAITests.unreadable
    #[test]
    fn unreadable_replies() {
        for json in ["not json", "{}", r#"{"status":"within_limit"}"#] {
            assert_eq!(
                reading(json.as_bytes(), None, account(), fixed_now()).err(),
                Some(Unavailability::UnreadableReply)
            );
        }
    }

    // NotionAITests.noFigures
    #[test]
    fn no_figures_is_no_limits() {
        let json =
            r#"{"window":{"window":"6h","used":4,"limit":0},"billingPeriodWindow":{"limit":100}}"#;
        assert_eq!(
            reading(json.as_bytes(), None, account(), fixed_now()).err(),
            Some(Unavailability::NoLimitsReported)
        );
    }

    // NotionAITests.length
    #[test]
    fn rolling_lengths() {
        for (token, kind, stated) in [
            ("5h", Kind::FiveHour, true),
            ("24h", Kind::Daily, true),
            ("1d", Kind::Daily, true),
            ("7d", Kind::Weekly, true),
            ("90m", Kind::Other { seconds: 5_400 }, true),
            ("soon", Kind::Credits, false),
            ("", Kind::Credits, false),
        ] {
            let (found, _, reports_length) = length(Some(token));
            assert_eq!(found, kind);
            assert_eq!(reports_length, stated);
        }
    }

    // NotionAITests.missingSession
    #[test]
    fn session_needs_token_v2() {
        assert_eq!(keep_token_v2(" "), None);
        assert_eq!(keep_token_v2("notion_user_id=1"), None);
        assert_eq!(
            keep_token_v2("token_v2=abc; other=x").as_deref(),
            Some("token_v2=abc")
        );
    }
}

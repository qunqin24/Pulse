use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use pulse_model::{
    AccountKey, Amounts, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde_json::{Map, Value};

pub struct Copilot;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Copilot,
    display_name: "GitHub Copilot",
    billing: Billing::Subscription,
    icon_resource: "github",
    credential: Credential::LocalLogin,
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "copilot",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://api.github.com/copilot_internal/user";
const LANES: [(&str, &str); 3] = [
    ("premium_interactions", "Premium requests"),
    ("chat", "Chat"),
    ("completions", "Completions"),
];

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

fn is_swift_whitespace(c: char) -> bool {
    c.is_whitespace()
        && !matches!(
            c,
            '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(n) => n.as_f64(),
        Value::String(text) => text.parse::<f64>().ok(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn boolean(value: Option<&Value>) -> Option<bool> {
    match value? {
        Value::Bool(flag) => Some(*flag),
        _ => None,
    }
}

fn count(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Bool(_) => None,
        other => number(Some(other)),
    }
}

fn parse_date(text: &str) -> Option<Instant> {
    if let Ok(date) = DateTime::parse_from_rfc3339(text) {
        return Some(date.with_timezone(&Utc));
    }
    let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    let midnight = date.and_hms_opt(0, 0, 0)?;
    Some(DateTime::from_naive_utc_and_offset(midnight, Utc))
}

fn reset_date(root: &Map<String, Value>) -> Option<Instant> {
    root.get("quota_reset_date_utc")
        .and_then(Value::as_str)
        .and_then(parse_date)
        .or_else(|| {
            root.get("quota_reset_date")
                .and_then(Value::as_str)
                .and_then(parse_date)
        })
}

fn plan_name(raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim_matches(is_swift_whitespace);
    if raw.is_empty() {
        return None;
    }
    Some(match raw.to_lowercase().as_str() {
        "individual" => "Individual".into(),
        "free" => "Free".into(),
        "business" => "Business".into(),
        "enterprise" => "Enterprise".into(),
        _ => raw.into(),
    })
}

fn quota_amounts(snapshot: &Map<String, Value>) -> Option<Amounts> {
    let limit = count(snapshot.get("entitlement"))?;
    if limit <= 0.0 || limit.is_nan() || limit >= 9_223_372_036_854_775_808.0 {
        return None;
    }
    let remaining_value = match snapshot.get("quota_remaining") {
        Some(value) => Some(value),
        None => snapshot.get("remaining"),
    };
    let remaining = count(remaining_value)?;
    if remaining.is_nan() || remaining < 0.0 || remaining > limit {
        return None;
    }
    Some(Amounts {
        used: limit - remaining,
        remaining: Some(remaining),
        limit,
        currency: None,
    })
}

fn window(
    snapshot: &Map<String, Value>,
    scope: &str,
    key: &str,
    resets: Option<Instant>,
) -> Option<UsageWindow> {
    let entitlement = number(snapshot.get("entitlement")).unwrap_or(0.0);
    let unlimited = boolean(snapshot.get("unlimited")).unwrap_or(false);
    let has_quota = boolean(snapshot.get("has_quota"));
    let credits_used = number(snapshot.get("credits_used")).unwrap_or(0.0);
    if has_quota == Some(false) && entitlement <= 0.0 && credits_used <= 0.0 {
        return None;
    }
    if has_quota.is_none()
        && !unlimited
        && entitlement <= 0.0
        && number(snapshot.get("remaining")).unwrap_or(0.0) <= 0.0
        && number(snapshot.get("percent_remaining")).unwrap_or(0.0) >= 100.0
    {
        return None;
    }
    if unlimited {
        return None;
    }
    let remaining = number(snapshot.get("percent_remaining"))?;
    let used = ((100.0 - remaining) / 100.0).clamp(0.0, 1.0);
    let overage = boolean(snapshot.get("overage_permitted"));
    let mut window = UsageWindow::new(
        format!("copilot.{key}"),
        Kind::Monthly,
        used,
        30 * 86_400,
        resets,
    );
    window.scope = Some(scope.into());
    window.reports_length = false;
    window.is_exhausted = remaining <= 0.0 && overage != Some(true);
    window.reports_exhaustion = overage.is_some();
    window.amounts = quota_amounts(snapshot);
    Some(window)
}

fn windows(root: &Map<String, Value>) -> Vec<UsageWindow> {
    let empty = Map::new();
    let snapshots = root
        .get("quota_snapshots")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let resets = reset_date(root);
    LANES
        .iter()
        .filter_map(|(key, scope)| {
            let snapshot = snapshots.get(*key)?.as_object()?;
            window(snapshot, scope, key, resets)
        })
        .collect()
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(Value::Object(root)) = serde_json::from_slice::<Value>(body) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let windows = windows(&root);
    if windows.is_empty() {
        return unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan_name(root.get("copilot_plan").and_then(Value::as_str));
    usage
}

#[async_trait]
impl UsageProvider for Copilot {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(token) = ctx.credential.as_deref().filter(|token| !token.is_empty()) else {
            return unavailable(ctx.account, Unavailability::SignedOut);
        };
        let mut request = Request::get(ENDPOINT);
        request
            .headers
            .insert("Authorization".into(), format!("token {token}"));
        request
            .headers
            .insert("Accept".into(), "application/json".into());
        request
            .headers
            .insert("X-Github-Api-Version".into(), "2025-04-01".into());
        request
            .headers
            .insert("Editor-Version".into(), "vscode/1.96.2".into());
        request
            .headers
            .insert("Editor-Plugin-Version".into(), "copilot-chat/0.26.7".into());
        let reply = match ctx.env.http.send(request).await {
            Ok(reply) => reply,
            Err(_) => return unavailable(ctx.account, Unavailability::Unreachable),
        };
        match reply.status {
            200 => reading(&reply.body, ctx.account, ctx.env.clock.now()),
            401 | 403 => unavailable(ctx.account, Unavailability::SignedOut),
            429 => unavailable(ctx.account, Unavailability::RateLimited),
            _ => unavailable(ctx.account, Unavailability::ServerError),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixed_now() -> Instant {
        DateTime::from_timestamp(1_779_264_000, 0).unwrap_or_default()
    }

    fn root(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }

    fn reset() -> Option<Instant> {
        parse_date("2026-10-01T00:00:00.000Z")
    }

    // CopilotParsingTests.normalReply
    #[test]
    fn normal_reply() {
        let root = root(json!({
            "copilot_plan": "individual",
            "quota_reset_date_utc": "2026-10-01T00:00:00.000Z",
            "quota_snapshots": {
                "premium_interactions": {"has_quota": true, "unlimited": false, "entitlement": 300, "remaining": 210, "percent_remaining": 70, "overage_permitted": false, "overage_count": 0},
                "chat": {"has_quota": true, "unlimited": false, "entitlement": 200, "remaining": 180, "percent_remaining": 90, "overage_permitted": false, "overage_count": 0},
                "completions": {"has_quota": true, "unlimited": false, "entitlement": 2000, "remaining": 1900, "percent_remaining": 95, "overage_permitted": false, "overage_count": 0}
            }
        }));
        let windows = windows(&root);
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec![
                "copilot.premium_interactions",
                "copilot.chat",
                "copilot.completions"
            ]
        );
        assert_eq!(
            windows
                .iter()
                .map(|w| w.scope.as_deref())
                .collect::<Vec<_>>(),
            vec![Some("Premium requests"), Some("Chat"), Some("Completions")]
        );
        assert!(windows.iter().all(|w| w.kind == Kind::Monthly));
        assert!(windows.iter().all(|w| !w.reports_length));
        assert!(windows.iter().all(|w| w.resets_at == reset()));
        assert!((windows[0].used_fraction - 0.30).abs() < 0.000_001);
        assert!((windows[1].used_fraction - 0.10).abs() < 0.000_001);
        assert!((windows[2].used_fraction - 0.05).abs() < 0.000_001);
        assert!(windows.iter().all(|w| !w.is_exhausted));
        assert_eq!(
            plan_name(root.get("copilot_plan").and_then(Value::as_str)).as_deref(),
            Some("Individual")
        );
    }

    // CopilotParsingTests.unissuedSpentAndUnlimited
    #[test]
    fn unissued_spent_and_unlimited() {
        let root = root(json!({
            "copilot_plan": "free",
            "quota_reset_date_utc": "2026-10-01T00:00:00.000Z",
            "quota_snapshots": {
                "premium_interactions": {"has_quota": false, "unlimited": false, "entitlement": 0, "remaining": 0, "percent_remaining": 0},
                "chat": {"has_quota": true, "unlimited": false, "entitlement": 200, "remaining": 0, "percent_remaining": 0, "overage_permitted": false, "overage_count": 0},
                "completions": {"has_quota": true, "unlimited": true, "entitlement": 0, "remaining": 0, "percent_remaining": 100}
            }
        }));
        let windows = windows(&root);
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["copilot.chat"]
        );
        assert_eq!(windows[0].used_fraction, 1.0);
        assert!(windows[0].is_exhausted);
    }

    // CopilotParsingTests.tokenBilledBusinessSeat
    #[test]
    fn token_billed_business_seat() {
        let root = root(json!({
            "copilot_plan": "business",
            "quota_reset_date_utc": "2026-12-01T00:00:00.000Z",
            "token_based_billing": true,
            "quota_snapshots": {
                "chat": {"credits_used": 0, "entitlement": 0, "has_quota": true, "overage_permitted": false, "percent_remaining": 100, "quota_remaining": 0, "remaining": 0, "unlimited": true},
                "completions": {"credits_used": 0, "entitlement": 0, "has_quota": true, "overage_permitted": false, "percent_remaining": 100, "quota_remaining": 0, "remaining": 0, "unlimited": true},
                "premium_interactions": {"credits_used": 40000, "entitlement": 40000, "has_quota": false, "overage_permitted": false, "percent_remaining": 0, "quota_remaining": 0, "remaining": 0, "unlimited": false}
            }
        }));
        let windows = windows(&root);
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["copilot.premium_interactions"]
        );
        assert_eq!(windows[0].used_fraction, 1.0);
        assert!(windows[0].is_exhausted);
        assert_eq!(windows[0].resets_at, parse_date("2026-12-01T00:00:00.000Z"));
        assert_eq!(
            plan_name(root.get("copilot_plan").and_then(Value::as_str)).as_deref(),
            Some("Business")
        );
        let amounts = windows[0].amounts.as_ref().expect("amounts");
        assert_eq!(amounts.used, 40_000.0);
        assert_eq!(amounts.remaining, Some(0.0));
        assert_eq!(amounts.limit, 40_000.0);
    }

    // CopilotParsingTests.numericQuotaUsesReportedRemainder
    #[test]
    fn numeric_quota_uses_reported_remainder() {
        let root = root(json!({
            "quota_snapshots": {
                "premium_interactions": {
                    "entitlement": 200, "quota_remaining": 72.6, "remaining": 72,
                    "credits_used": 500, "percent_remaining": 36
                }
            }
        }));
        let windows = windows(&root);
        let amounts = windows[0].amounts.as_ref().expect("amounts");
        assert!((amounts.used - (200.0 - 72.6)).abs() < 1e-9);
        assert_eq!(amounts.remaining, Some(72.6));
        assert_eq!(amounts.limit, 200.0);
        assert!((windows[0].used_fraction - 0.64).abs() < 1e-9);
    }

    // CopilotParsingTests.invalidNumericQuotaKeepsPercentage
    #[test]
    fn invalid_numeric_quota_keeps_percentage() {
        for extra in [
            json!({}),
            json!({"remaining": -1}),
            json!({"remaining": 201}),
            json!({"remaining": true}),
        ] {
            let mut snapshot = json!({
                "entitlement": 200, "credits_used": 80, "percent_remaining": 60
            });
            if let (Some(target), Some(source)) = (snapshot.as_object_mut(), extra.as_object()) {
                for (key, value) in source {
                    target.insert(key.clone(), value.clone());
                }
            }
            let root = root(json!({"quota_snapshots": {"premium_interactions": snapshot}}));
            let windows = windows(&root);
            let window = &windows[0];
            assert!(window.amounts.is_none());
            assert!((window.used_fraction - 0.40).abs() < 1e-9);
        }
    }

    // CopilotParsingTests.overagePermittedIsNotSpent
    #[test]
    fn overage_permitted_is_not_spent() {
        let root = root(json!({
            "copilot_plan": "business",
            "quota_reset_date_utc": "2026-10-01T00:00:00.000Z",
            "quota_snapshots": {
                "chat": {"has_quota": true, "unlimited": false, "entitlement": 200, "remaining": 0, "percent_remaining": 0, "overage_permitted": true, "overage_count": 37}
            }
        }));
        let windows = windows(&root);
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["copilot.chat"]
        );
        assert_eq!(windows[0].used_fraction, 1.0);
        assert!(!windows[0].is_exhausted);
        assert!(windows[0].reports_exhaustion);
    }

    // CopilotParsingTests.olderShapeWithoutHasQuotaFlag
    #[test]
    fn older_shape_without_has_quota_flag() {
        let root = root(json!({
            "copilot_plan": "individual",
            "quota_reset_date": "2026-10-01",
            "quota_snapshots": {
                "chat": {"unlimited": false, "entitlement": 0, "remaining": 0, "percent_remaining": 100},
                "completions": {"unlimited": false, "entitlement": 2000, "remaining": 0, "percent_remaining": 0}
            }
        }));
        let windows = windows(&root);
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["copilot.completions"]
        );
        assert_eq!(windows[0].used_fraction, 1.0);
        assert!(windows[0].is_exhausted);
        assert_eq!(windows[0].resets_at, reset());
    }

    // CopilotParsingTests.emptyReplyDrawsNothing
    #[test]
    fn empty_reply_draws_nothing() {
        let root = root(json!({"copilot_plan": null}));
        assert!(windows(&root).is_empty());
        assert_eq!(
            plan_name(root.get("copilot_plan").and_then(Value::as_str)),
            None
        );
    }

    // CopilotParsingTests.missingSnapshotsKey
    #[test]
    fn missing_snapshots_key() {
        assert!(windows(&root(json!({}))).is_empty());
        assert!(windows(&root(json!({"copilot_plan": "individual"}))).is_empty());
    }

    // CopilotParsingTests.planNameMapping
    #[test]
    fn plan_name_mapping() {
        assert_eq!(plan_name(Some("individual")).as_deref(), Some("Individual"));
        assert_eq!(plan_name(Some("FREE")).as_deref(), Some("Free"));
        assert_eq!(plan_name(Some("business")).as_deref(), Some("Business"));
        assert_eq!(plan_name(Some("enterprise")).as_deref(), Some("Enterprise"));
        assert_eq!(plan_name(Some("  business  ")).as_deref(), Some("Business"));
        assert_eq!(
            plan_name(Some("MysteryPlan")).as_deref(),
            Some("MysteryPlan")
        );
        assert_eq!(plan_name(Some("")), None);
        assert_eq!(plan_name(None), None);
    }

    // CopilotParsingTests.garbageReplyIsNotAnObject
    #[test]
    fn garbage_reply_is_not_an_object() {
        let usage = reading(
            b"<html>rate limited</html>",
            AccountKey::primary(ProviderId::Copilot),
            fixed_now(),
        );
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::UnreadableReply
            }
        );
    }
}

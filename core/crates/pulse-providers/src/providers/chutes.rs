use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use serde_json::{Map, Value};

pub struct Chutes;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Chutes,
    display_name: "Chutes",
    billing: Billing::Subscription,
    icon_resource: "chutes",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "chutes",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://api.chutes.ai/users/me/subscription_usage";
const RESET_KEYS: [&str; 7] = [
    "resetat",
    "resetsat",
    "nextresetat",
    "renewsat",
    "periodend",
    "currentperiodend",
    "windowend",
];
const LIMIT_KEYS: [&str; 7] = [
    "limit",
    "cap",
    "max",
    "quota",
    "monthlylimit",
    "requestlimit",
    "tokenlimit",
];
const USED_KEYS: [&str; 7] = [
    "used",
    "usage",
    "consumed",
    "requests",
    "requestcount",
    "tokens",
    "tokenusage",
];
const REMAINING_KEYS: [&str; 3] = ["remaining", "available", "left"];
const PERCENT_USED_KEYS: [&str; 3] = ["percentused", "usagepercent", "usedpercent"];
const MONTHLY_KEYS: [&str; 3] = ["monthly", "monthlyusage", "billingperiod"];

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

fn normalized(key: &str) -> String {
    key.to_lowercase()
        .chars()
        .filter(|c| c.is_alphabetic() || c.is_numeric())
        .collect()
}

fn swift_whitespace(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n' | '\r')
}

fn value<'a>(object: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for key in keys {
        let found = object
            .iter()
            .find(|(name, _)| normalized(name) == *key)
            .map(|(_, entry)| entry);
        if let Some(entry) = found {
            if !entry.is_null() {
                return Some(entry);
            }
        }
    }
    None
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(n) => n.as_f64().filter(|v| v.is_finite()),
        Value::String(text) => text
            .trim_matches(swift_whitespace)
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite()),
        _ => None,
    }
}

fn flag(value: Option<&Value>) -> Option<bool> {
    match value? {
        Value::Bool(flag) => Some(*flag),
        Value::Number(n) => match n.as_f64() {
            Some(0.0) => Some(false),
            Some(1.0) => Some(true),
            _ => None,
        },
        _ => None,
    }
}

fn instant_from_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let whole = seconds.floor();
    let fraction = seconds - whole;
    let mut secs = whole as i64;
    let mut nanos = (fraction * 1_000_000_000.0).round() as i64;
    if nanos >= 1_000_000_000 {
        secs = secs.checked_add(1)?;
        nanos -= 1_000_000_000;
    }
    if !(0..1_000_000_000).contains(&nanos) {
        return None;
    }
    DateTime::from_timestamp(secs, nanos as u32)
}

fn profile_date(text: &str) -> Option<Instant> {
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn date(value: Option<&Value>) -> Option<Instant> {
    if let Some(Value::String(text)) = value {
        if let Some(parsed) = profile_date(text) {
            return Some(parsed);
        }
    }
    let number = number(value)?;
    if number <= 0.0 {
        return None;
    }
    let seconds = if number > 10_000_000_000.0 {
        number / 1_000.0
    } else {
        number
    };
    instant_from_seconds(seconds)
}

fn stated_seconds(payload: &Map<String, Value>) -> Option<i64> {
    let units: [(&[&str], f64); 3] = [
        (&["windowminutes", "periodminutes", "durationminutes"], 60.0),
        (&["windowhours", "periodhours", "durationhours"], 3_600.0),
        (&["windowseconds", "periodseconds", "durationseconds"], 1.0),
    ];
    for (keys, multiplier) in units {
        if let Some(amount) = number(value(payload, keys)) {
            if amount > 0.0 {
                let seconds = (amount * multiplier).round();
                if (3_600.0..i32::MAX as f64).contains(&seconds) {
                    return Some(seconds as i64);
                }
                return None;
            }
        }
    }
    None
}

fn rolling_named(key: &str) -> Option<Option<i64>> {
    match key {
        "rolling" | "rollingwindow" => Some(None),
        "rolling4h" | "fourhour" | "fourhourusage" | "window4h" => Some(Some(4 * 3_600)),
        _ => None,
    }
}

fn rolling(body: &Map<String, Value>) -> Option<(&Map<String, Value>, i64)> {
    let mut entries: Vec<_> = body.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    for (key, value) in entries {
        let Some(named) = rolling_named(&normalized(key)) else {
            continue;
        };
        let Some(payload) = value.as_object() else {
            continue;
        };
        let Some(seconds) = stated_seconds(payload).or(named) else {
            continue;
        };
        return Some((payload, seconds));
    }
    None
}

fn figures(payload: &Map<String, Value>) -> Option<(f64, f64)> {
    if let Some(percent) = number(value(payload, &PERCENT_USED_KEYS)) {
        if percent >= 0.0 {
            return Some((percent, 100.0));
        }
    }
    let limit = number(value(payload, &LIMIT_KEYS))?;
    if limit <= 0.0 {
        return None;
    }
    if let Some(used) = number(value(payload, &USED_KEYS)) {
        if used >= 0.0 {
            return Some((used, limit));
        }
    }
    if let Some(remaining) = number(value(payload, &REMAINING_KEYS)) {
        if remaining >= 0.0 {
            return Some(((limit - remaining).max(0.0), limit));
        }
    }
    None
}

fn is_active(subscription: &Map<String, Value>) -> Option<bool> {
    if let Some(active) = flag(value(subscription, &["active", "isactive"])) {
        return Some(active);
    }
    let status = value(subscription, &["status", "state"])?
        .as_str()?
        .to_lowercase();
    if status == "active" {
        return Some(true);
    }
    if [
        "free",
        "inactive",
        "canceled",
        "cancelled",
        "expired",
        "none",
    ]
    .contains(&status.as_str())
    {
        return Some(false);
    }
    None
}

fn rolling_kind(seconds: i64) -> Kind {
    match seconds {
        18_000 => Kind::FiveHour,
        86_400 => Kind::Daily,
        other => Kind::Other { seconds: other },
    }
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(parsed) = serde_json::from_slice::<Value>(body) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Value::Object(root) = parsed else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let wrapped = value(&root, &["data", "result"]).and_then(Value::as_object);
    let body = wrapped.unwrap_or(&root);
    let empty = Map::new();
    let subscription = value(body, &["subscription", "currentsubscription"])
        .and_then(Value::as_object)
        .unwrap_or(&empty);

    let mut windows: Vec<UsageWindow> = vec![];

    if let Some((payload, seconds)) = rolling(body) {
        if let Some((used, limit)) = figures(payload) {
            let mut window = UsageWindow::new(
                "chutes.rolling",
                rolling_kind(seconds),
                used / limit,
                seconds,
                date(value(payload, &RESET_KEYS)),
            );
            window.is_exhausted = used >= limit;
            windows.push(window);
        }
    }

    if let Some(payload) = value(body, &MONTHLY_KEYS).and_then(Value::as_object) {
        if let Some((used, limit)) = figures(payload) {
            let mut window = UsageWindow::new(
                "chutes.monthly",
                Kind::Monthly,
                used / limit,
                30 * 86_400,
                date(value(payload, &RESET_KEYS)),
            );
            window.reports_length = false;
            window.is_exhausted = used >= limit;
            windows.push(window);
        }
    }

    if windows.is_empty() {
        let reason = if is_active(subscription) == Some(false) {
            Unavailability::NoPlan
        } else {
            Unavailability::NoLimitsReported
        };
        return unavailable(account, reason);
    }
    windows.sort_by_key(|window| window.window_seconds);
    let plan = value(subscription, &["planname", "plan", "tier"])
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|plan| !plan.is_empty())
        .map(str::to_owned);
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    usage
}

#[async_trait]
impl UsageProvider for Chutes {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let request = profile_http::bearer(ENDPOINT, key);
        let result = ctx
            .env
            .http
            .send(request)
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused));
        match result {
            Ok(body) => reading(&body, ctx.account, ctx.env.clock.now()),
            Err(reason) => unavailable(ctx.account, reason),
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

    fn reading_value(json: Value) -> ProviderUsage {
        reading(
            json.to_string().as_bytes(),
            AccountKey::primary(ProviderId::Chutes),
            fixed_now(),
        )
    }

    // ChutesTests.windows
    #[test]
    fn windows() {
        let usage = reading_value(json!({
            "subscription": {"active": true, "plan_name": "Pro"},
            "monthly": {"used": 250, "limit": 1000, "resets_at": "2026-07-01T00:00:00Z"},
            "rolling_window": {"requests": 40, "limit": 100, "window_minutes": 240, "reset_at": "2026-06-13T18:00:00Z"}
        }));
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("Pro"));
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Other { seconds: 14_400 }, Kind::Monthly]
        );
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.4, 0.25]
        );
        assert_eq!(
            usage.windows[0].resets_at,
            profile_date("2026-06-13T18:00:00Z")
        );
        assert!(usage.windows[0].reports_length);
        assert_eq!(
            usage.windows[1].resets_at,
            profile_date("2026-07-01T00:00:00Z")
        );
        assert!(!usage.windows[1].reports_length);
    }

    // ChutesTests.unstatedLength
    #[test]
    fn unstated_length() {
        let usage = reading_value(json!({
            "rolling_window": {"requests": 40, "limit": 100},
            "four_hour": {"used": 10, "limit": 100}
        }));
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.1]
        );
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Other { seconds: 14_400 }]
        );
    }

    // ChutesTests.remainderAndPercent
    #[test]
    fn remainder_and_percent() {
        let usage = reading_value(json!({
            "data": {
                "monthly": {"remaining": 600, "limit": 1000},
                "fourHour": {"percent_used": 0.5}
            }
        }));
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.005, 0.4]
        );
    }

    // ChutesTests.noPlan
    #[test]
    fn no_plan() {
        let usage = reading_value(json!({"subscription": {"active": false, "status": "free"}}));
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoPlan
            }
        );
    }

    // ChutesTests.unreadable
    #[test]
    fn unreadable() {
        for text in ["not json", "[1]"] {
            let usage = reading(
                text.as_bytes(),
                AccountKey::primary(ProviderId::Chutes),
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

    // ChutesTests.noFigures
    #[test]
    fn no_figures() {
        let usage = reading_value(json!({
            "monthly": {"used": 5, "limit": 0},
            "rolling_4h": {"used": -2, "limit": 100}
        }));
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }
}

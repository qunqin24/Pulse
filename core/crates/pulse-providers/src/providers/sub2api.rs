use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, gateway};
use async_trait::async_trait;
use pulse_model::{
    CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;

pub struct Sub2API;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Sub2api,
    display_name: "sub2api",
    billing: Billing::Api,
    icon_resource: "sub2api",
    credential: Credential::KeyAndAddress,
    brand_colour: Some(0x3875F6),
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "sub2api",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[async_trait]
impl UsageProvider for Sub2API {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let scope = gateway::scope(ctx.server_address.as_deref(), ctx.credential.as_deref());
        let mut usage = read(&ctx).await;
        usage.source_scope = scope;
        usage
    }
}

async fn read(ctx: &FetchContext<'_>) -> ProviderUsage {
    let key = match ctx.credential.as_deref().filter(|key| !key.is_empty()) {
        Some(key) => key,
        None => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyMissing);
        }
    };
    let typed = ctx.server_address.as_deref().map(str::trim).unwrap_or("");
    if typed.is_empty() {
        return ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::ServerAddressMissing,
        );
    }
    let Some(endpoint) = usage_url(typed) else {
        return ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::ServerAddressRefused,
        );
    };
    let mut request = Request::get(endpoint);
    request
        .headers
        .insert("Authorization".into(), format!("Bearer {key}"));
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    let reply = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(reason) => return ProviderUsage::unavailable(ctx.account.clone(), reason),
    };
    match reply.status {
        200 => {}
        401 | 403 => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyRefused);
        }
        429 => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::RateLimited);
        }
        _ => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ServerError);
        }
    }
    let reply: Reply = match serde_json::from_slice(&reply.body) {
        Ok(reply) => reply,
        Err(_) => {
            return ProviderUsage::unavailable(
                ctx.account.clone(),
                Unavailability::UnreadableReply,
            );
        }
    };
    if reply.is_valid == Some(false) {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyRefused);
    }
    let windows = windows(&reply);
    let wallet = wallet(&reply);
    if windows.is_empty() && wallet.is_none() {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::NoLimitsReported);
    }
    let has_balance = wallet.is_some();
    let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(ctx.env.clock.now()));
    usage.windows = windows;
    usage.plan = reply.plan_name.filter(|name| !name.is_empty());
    usage.credit_remaining = wallet;
    usage.has_balance = has_balance;
    usage
}

fn usage_url(typed: &str) -> Option<String> {
    gateway::root(typed, &["/v1", "/v1/usage"]).map(|root| format!("{root}/v1/usage"))
}

#[derive(Deserialize)]
struct Quota {
    limit: Option<f64>,
    used: Option<f64>,
    remaining: Option<f64>,
    unit: Option<String>,
}

#[derive(Deserialize)]
struct Subscription {
    #[serde(rename = "daily_usage_usd")]
    daily_usage: Option<f64>,
    #[serde(rename = "weekly_usage_usd")]
    weekly_usage: Option<f64>,
    #[serde(rename = "monthly_usage_usd")]
    monthly_usage: Option<f64>,
    #[serde(rename = "daily_limit_usd")]
    daily_limit: Option<f64>,
    #[serde(rename = "weekly_limit_usd")]
    weekly_limit: Option<f64>,
    #[serde(rename = "monthly_limit_usd")]
    monthly_limit: Option<f64>,
}

#[derive(Deserialize)]
struct RateLimit {
    window: Option<String>,
    limit: Option<f64>,
    used: Option<f64>,
    remaining: Option<f64>,
    reset_at: Option<String>,
}

#[derive(Deserialize)]
struct Reply {
    #[serde(rename = "isValid")]
    is_valid: Option<bool>,
    #[serde(rename = "planName")]
    plan_name: Option<String>,
    balance: Option<f64>,
    remaining: Option<f64>,
    unit: Option<String>,
    quota: Option<Quota>,
    subscription: Option<Subscription>,
    #[serde(rename = "rate_limits")]
    rate_limits: Option<Vec<RateLimit>>,
}

fn windows(reply: &Reply) -> Vec<UsageWindow> {
    let mut windows = vec![];
    for rate in reply.rate_limits.as_deref().unwrap_or(&[]) {
        let Some(label) = rate
            .window
            .as_deref()
            .map(|label| label.trim_matches([' ', '\t']))
            .filter(|label| !label.is_empty())
        else {
            continue;
        };
        let Some(seconds) = seconds_of(label) else {
            continue;
        };
        let Some(fraction) = fraction(rate.used, rate.limit) else {
            continue;
        };
        let mut window = UsageWindow::new(
            format!("rate.{}", label.to_lowercase()),
            kind_of_length(seconds),
            fraction,
            seconds,
            date(rate.reset_at.as_deref()),
        );
        window.reports_length = true;
        window.is_exhausted = is_spent(rate.remaining);
        windows.push(window);
    }
    if let Some(quota) = &reply.quota {
        if let Some(fraction) = fraction(quota.used, quota.limit) {
            let mut window = UsageWindow::new("quota", Kind::Spend, fraction, 30 * 86_400, None);
            window.reports_length = false;
            window.is_exhausted = is_spent(quota.remaining);
            windows.push(window);
        }
    }
    if let Some(subscription) = &reply.subscription {
        let periods = [
            (
                "daily",
                Kind::Daily,
                86_400,
                subscription.daily_usage,
                subscription.daily_limit,
            ),
            (
                "weekly",
                Kind::Weekly,
                7 * 86_400,
                subscription.weekly_usage,
                subscription.weekly_limit,
            ),
            (
                "monthly",
                Kind::Monthly,
                30 * 86_400,
                subscription.monthly_usage,
                subscription.monthly_limit,
            ),
        ];
        for (id, kind, seconds, used, limit) in periods {
            let Some(fraction) = fraction(used, limit) else {
                continue;
            };
            let mut window =
                UsageWindow::new(format!("subscription.{id}"), kind, fraction, seconds, None);
            window.reports_length = false;
            windows.push(window);
        }
    }
    windows.sort_by_key(|window| window.window_seconds);
    windows
}

fn seconds_of(window: &str) -> Option<i64> {
    let text = window.to_lowercase();
    let unit = text.chars().next_back()?;
    let count_text = text.strip_suffix(unit)?;
    if count_text.is_empty() {
        return None;
    }
    let count = count_text.parse::<i64>().ok()?;
    if count <= 0 {
        return None;
    }
    match unit {
        'h' => count.checked_mul(3_600),
        'd' => count.checked_mul(86_400),
        _ => None,
    }
}

fn kind_of_length(seconds: i64) -> Kind {
    match seconds {
        18_000 => Kind::FiveHour,
        86_400 => Kind::Daily,
        604_800 => Kind::Weekly,
        _ => Kind::Other { seconds },
    }
}

fn fraction(used: Option<f64>, limit: Option<f64>) -> Option<f64> {
    let limit = limit.filter(|limit| limit.is_finite() && *limit > 0.0)?;
    let used = used.filter(|used| used.is_finite())?;
    Some((used / limit).clamp(0.0, 1.0))
}

fn is_spent(remaining: Option<f64>) -> bool {
    remaining.is_some_and(|remaining| remaining.is_finite() && remaining <= 0.0)
}

fn wallet(reply: &Reply) -> Option<CreditAmount> {
    let wallet_only = reply.quota.is_none() && reply.subscription.is_none();
    let amount = reply
        .balance
        .or(if wallet_only { reply.remaining } else { None })?;
    if !amount.is_finite() {
        return None;
    }
    let currency = currency(reply)?;
    Some(CreditAmount { amount, currency })
}

fn currency(reply: &Reply) -> Option<String> {
    let raw = reply
        .unit
        .as_deref()
        .or(reply.quota.as_ref().and_then(|quota| quota.unit.as_deref()));
    let Some(raw) = raw else {
        return Some("USD".into());
    };
    let unit = raw.trim_matches([' ', '\t']).to_uppercase();
    if unit.is_empty() {
        return Some("USD".into());
    }
    let letters = unit.chars().count() == 3 && unit.chars().all(|c| c.is_ascii_alphabetic());
    letters.then_some(unit)
}

fn date(text: Option<&str>) -> Option<Instant> {
    let text = text?;
    if text.is_empty() {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&chrono::Utc))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(json: &str) -> Reply {
        serde_json::from_str(json).unwrap()
    }

    // Sub2APIParsingTests.routeIsAppendedOnce
    #[test]
    fn route_is_appended_once() {
        let expected = "https://sub.example.com/v1/usage";
        for typed in [
            "sub.example.com",
            "https://sub.example.com",
            "https://sub.example.com/",
            "https://sub.example.com/v1",
            "https://sub.example.com/v1/",
            "https://sub.example.com/v1/usage",
            "https://sub.example.com/v1/usage/",
        ] {
            assert_eq!(usage_url(typed).as_deref(), Some(expected), "{typed}");
        }
    }

    // Sub2APIParsingTests.sharedRuleApplies
    #[test]
    fn shared_rule_applies() {
        assert!(usage_url("http://sub.example.com").is_none());
        assert!(usage_url("https://user:pw@evil.example/").is_none());
    }

    // Sub2APIParsingTests.walletReportsMoneyAndNoWindows
    #[test]
    fn wallet_reports_money_and_no_windows() {
        let reply: Reply = serde_json::from_slice(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/sub2api-wallet.json"
        ))
        .unwrap();
        let wallet = wallet(&reply).unwrap();
        assert_eq!(wallet.currency, "USD");
        assert!((wallet.amount - 16.33538288).abs() < 0.000001);
        assert!(windows(&reply).is_empty());
    }

    // Sub2APIParsingTests.remainingIsNotAlwaysMoney
    #[test]
    fn remaining_is_not_always_money() {
        let quota: Reply = serde_json::from_slice(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/sub2api-quota.json"
        ))
        .unwrap();
        assert!(wallet(&quota).is_none());
        let subscription: Reply = serde_json::from_slice(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/sub2api-subscription.json"
        ))
        .unwrap();
        assert!(wallet(&subscription).is_none());
    }

    // Sub2APIParsingTests.unknownUnitIsNotMoney
    #[test]
    fn unknown_unit_is_not_money() {
        let reply = decode(r#"{"balance": 500, "unit": "credits"}"#);
        assert_eq!(currency(&reply), None);
        assert!(wallet(&reply).is_none());
    }

    // Sub2APIParsingTests.missingUnitIsUSD
    #[test]
    fn missing_unit_is_usd() {
        let reply = decode(r#"{"balance": 5}"#);
        assert_eq!(currency(&reply).as_deref(), Some("USD"));
    }

    // Sub2APIParsingTests.quotaAndRateLimitsBecomeWindows
    #[test]
    fn quota_and_rate_limits_become_windows() {
        let reply: Reply = serde_json::from_slice(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/sub2api-quota.json"
        ))
        .unwrap();
        let windows = windows(&reply);
        assert_eq!(
            windows
                .iter()
                .map(|window| window.id.as_str())
                .collect::<Vec<_>>(),
            vec!["rate.5h", "rate.7d", "quota"]
        );
        assert_eq!(windows[0].kind, Kind::FiveHour);
        assert_eq!(windows[1].kind, Kind::Weekly);
        assert_eq!(windows[2].kind, Kind::Spend);
        assert!((windows[2].used_fraction - 0.25).abs() < 0.0001);
    }

    // Sub2APIParsingTests.onlyRateLimitsReportTheirLength
    #[test]
    fn only_rate_limits_report_their_length() {
        let reply: Reply = serde_json::from_slice(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/sub2api-quota.json"
        ))
        .unwrap();
        let windows = windows(&reply);
        assert!(windows[0].reports_length);
        assert_eq!(windows[0].window_seconds, 5 * 3_600);
        assert!(windows[0].resets_at.is_some());
        assert!(!windows[2].reports_length);
        assert!(windows[2].resets_at.is_none());
    }

    // Sub2APIParsingTests.subscriptionPeriodsHaveNoClock
    #[test]
    fn subscription_periods_have_no_clock() {
        let reply: Reply = serde_json::from_slice(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/sub2api-subscription.json"
        ))
        .unwrap();
        let windows = windows(&reply);
        assert_eq!(
            windows
                .iter()
                .map(|window| window.id.as_str())
                .collect::<Vec<_>>(),
            vec!["subscription.daily", "subscription.weekly"]
        );
        assert!(windows.iter().all(|window| !window.reports_length));
        assert!(windows.iter().all(|window| window.resets_at.is_none()));
        assert!((windows[0].used_fraction - 0.32).abs() < 0.0001);
    }

    // Sub2APIParsingTests.absentLimitProducesNoWindow
    #[test]
    fn absent_limit_produces_no_window() {
        assert_eq!(fraction(Some(5.0), None), None);
        assert_eq!(fraction(Some(5.0), Some(0.0)), None);
        assert_eq!(fraction(Some(5.0), Some(f64::INFINITY)), None);
        assert_eq!(fraction(None, Some(10.0)), None);
    }

    // Sub2APIParsingTests.spentComesFromTheProvider
    #[test]
    fn spent_comes_from_the_provider() {
        assert!(!is_spent(None));
        assert!(!is_spent(Some(0.5)));
        assert!(is_spent(Some(0.0)));
        assert!(is_spent(Some(-1.0)));
    }

    // Sub2APIParsingTests.windowLabelsAreParsed
    #[test]
    fn window_labels_are_parsed() {
        assert_eq!(seconds_of("5h"), Some(5 * 3_600));
        assert_eq!(seconds_of("1d"), Some(86_400));
        assert_eq!(seconds_of("7D"), Some(7 * 86_400));
        assert_eq!(seconds_of("30m"), None);
        assert_eq!(seconds_of("week"), None);
        assert_eq!(seconds_of("0h"), None);
        assert_eq!(
            kind_of_length(3 * 3_600),
            Kind::Other { seconds: 3 * 3_600 }
        );
    }

    // Sub2APIParsingTests.refusalIsInTheBody
    #[test]
    fn refusal_is_in_the_body() {
        let reply: Reply = serde_json::from_slice(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/sub2api-refused.json"
        ))
        .unwrap();
        assert_eq!(reply.is_valid, Some(false));
    }
}

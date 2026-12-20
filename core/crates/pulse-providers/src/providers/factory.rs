use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, TimeDelta, Utc};
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use url::Url;

pub struct Factory;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Factory,
    display_name: "Factory",
    billing: Billing::Subscription,
    icon_resource: "extension",
    brand_colour: None,
    credential: Credential::ApiKey { optional: false },
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "factory",
    discovery_paths: &[".factory"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const BASE: &str = "https://api.factory.ai";

fn trimmed(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c == '\t'
            || (c.is_whitespace()
                && !matches!(
                    c,
                    '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
                ))
    })
}
fn iso_date(text: &str) -> Option<Instant> {
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}
fn from_epoch_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let micros = (seconds * 1_000_000.0).round();
    if !micros.is_finite() || micros < i64::MIN as f64 || micros > i64::MAX as f64 {
        return None;
    }
    DateTime::from_timestamp_micros(micros as i64)
}
fn epoch(number: f64) -> Option<Instant> {
    if !number.is_finite() || number <= 0.0 {
        return None;
    }
    let seconds = if number > 1e12 {
        number / 1_000.0
    } else {
        number
    };
    from_epoch_seconds(seconds)
}
fn add_seconds(now: Instant, seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let micros = (seconds * 1_000_000.0).round();
    if !micros.is_finite() || micros < i64::MIN as f64 || micros > i64::MAX as f64 {
        return None;
    }
    now.checked_add_signed(TimeDelta::microseconds(micros as i64))
}
fn request(url: impl Into<String>, key: &str) -> pulse_platform::Request {
    let mut request = profile_http::bearer(url, key);
    request
        .headers
        .insert("x-factory-client".into(), "web-app".into());
    request
        .headers
        .insert("Origin".into(), "https://app.factory.ai".into());
    request
        .headers
        .insert("Referer".into(), "https://app.factory.ai/".into());
    request
}

#[derive(Clone, Copy)]
struct FactoryDate {
    date: Option<Instant>,
}
impl<'de> Deserialize<'de> for FactoryDate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let date = match value {
            Value::Number(n) => n.as_f64().and_then(epoch),
            Value::String(s) => s
                .parse::<f64>()
                .ok()
                .and_then(epoch)
                .or_else(|| iso_date(&s)),
            _ => None,
        };
        Ok(Self { date })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Me {
    organization: Option<Organization>,
    user_profile: Option<Profile>,
}
#[derive(Deserialize)]
struct Organization {
    subscription: Option<Subscription>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Subscription {
    factory_tier: Option<String>,
    orb_subscription: Option<Orb>,
}
#[derive(Deserialize)]
struct Orb {
    plan: Option<Plan>,
}
#[derive(Deserialize)]
struct Plan {
    name: Option<String>,
}
#[derive(Deserialize)]
struct Profile {
    id: Option<String>,
}
fn capitalized(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut word_start = true;
    for c in text.chars() {
        if c.is_whitespace() {
            word_start = true;
            output.push(c);
        } else if word_start {
            output.extend(c.to_uppercase());
            word_start = false;
        } else {
            output.extend(c.to_lowercase());
        }
    }
    output
}
fn account(from: &[u8]) -> (Option<String>, Option<String>) {
    let Ok(me) = serde_json::from_slice::<Me>(from) else {
        return (None, None);
    };
    let subscription = me.organization.and_then(|org| org.subscription);
    let orb_name = subscription
        .as_ref()
        .and_then(|s| s.orb_subscription.as_ref())
        .and_then(|o| o.plan.as_ref())
        .and_then(|p| p.name.as_deref())
        .map(|name| trimmed(name).to_owned());
    let tier = subscription
        .and_then(|s| s.factory_tier)
        .map(|tier| capitalized(&tier));
    let plan = [orb_name, tier]
        .into_iter()
        .flatten()
        .find(|name| !trimmed(name).is_empty())
        .map(|name| trimmed(&name).to_owned());
    let user_id = me
        .user_profile
        .and_then(|profile| profile.id)
        .map(|id| trimmed(&id).to_owned())
        .filter(|id| !id.is_empty());
    (plan, user_id)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limits {
    uses_token_rate_limits_billing: Option<bool>,
    limits: Option<Pools>,
    extra_usage_balance_cents: Option<i64>,
    extra_usage_allowed: Option<bool>,
}
#[derive(Deserialize)]
struct Pools {
    standard: Option<Pool>,
    core: Option<Pool>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pool {
    five_hour: Option<PoolWindow>,
    weekly: Option<PoolWindow>,
    monthly: Option<PoolWindow>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PoolWindow {
    used_percent: Option<f64>,
    window_end: Option<FactoryDate>,
    seconds_remaining: Option<f64>,
}
fn extra_usage(reply: &Limits) -> Option<CreditAmount> {
    let cents = reply.extra_usage_balance_cents?;
    if cents < 0 || !(cents > 0 || reply.extra_usage_allowed == Some(true)) {
        return None;
    }
    Some(CreditAmount {
        amount: cents as f64 / 100.0,
        currency: "USD".into(),
    })
}
fn windows_of(pool: &Pool, scope: Option<&str>, now: Instant) -> Vec<UsageWindow> {
    let shapes = [
        (
            pool.five_hour.as_ref(),
            "fiveHour",
            Kind::FiveHour,
            5 * 3600,
            true,
        ),
        (
            pool.weekly.as_ref(),
            "weekly",
            Kind::Weekly,
            7 * 86400,
            true,
        ),
        (
            pool.monthly.as_ref(),
            "monthly",
            Kind::Monthly,
            30 * 86400,
            false,
        ),
    ];
    let mut windows = vec![];
    for (shape, name, kind, seconds, reports_length) in shapes {
        let Some(window) = shape else { continue };
        let Some(percent) = window.used_percent else {
            continue;
        };
        if !percent.is_finite() || percent < 0.0 {
            continue;
        }
        let reset = match window.seconds_remaining {
            Some(remaining) if remaining.is_finite() && remaining > 0.0 => {
                add_seconds(now, remaining)
            }
            _ => window
                .window_end
                .and_then(|end| end.date)
                .filter(|end| *end > now),
        };
        if reset.is_none() && window.window_end.and_then(|end| end.date).is_some() {
            continue;
        }
        let scope_prefix = scope
            .map(|s| format!("{}.", s.to_lowercase()))
            .unwrap_or_default();
        let mut result = UsageWindow::new(
            format!("factory.{scope_prefix}{name}"),
            kind,
            percent / 100.0,
            seconds,
            reset,
        );
        result.scope = scope.map(str::to_owned);
        result.reports_length = reports_length;
        result.is_exhausted = percent >= 100.0;
        windows.push(result);
    }
    windows
}
fn limits_reading(
    data: &[u8],
    plan: Option<&str>,
    account: AccountKey,
    now: Instant,
) -> Option<ProviderUsage> {
    let reply = serde_json::from_slice::<Limits>(data).ok()?;
    if reply.uses_token_rate_limits_billing != Some(true) {
        return None;
    }
    let pools = reply.limits.as_ref()?;
    let mut windows = pools
        .standard
        .as_ref()
        .map(|pool| windows_of(pool, None, now))
        .unwrap_or_default();
    if let Some(core) = pools.core.as_ref() {
        let core_windows = windows_of(core, Some("Core"), now);
        if core_windows
            .iter()
            .any(|window| window.used_fraction > 0.0 || window.resets_at.is_some())
        {
            windows.extend(core_windows);
        }
    }
    let balance = extra_usage(&reply);
    if windows.is_empty() && balance.is_none() {
        return Some(ProviderUsage::unavailable(
            account,
            Unavailability::NoLimitsReported,
        ));
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan.map(str::to_owned);
    usage.has_balance = balance.is_some();
    usage.credit_remaining = balance;
    Some(usage)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Usage {
    usage: Option<Period>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Period {
    start_date: Option<FactoryDate>,
    end_date: Option<FactoryDate>,
    standard: Option<Tokens>,
    premium: Option<Tokens>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tokens {
    user_tokens: Option<f64>,
    total_allowance: Option<f64>,
    used_ratio: Option<f64>,
}
const UNLIMITED: f64 = 1e12;
fn fraction(tokens: &Tokens) -> Option<f64> {
    let used = tokens.user_tokens.filter(|n| n.is_finite() && *n >= 0.0);
    let allowance = tokens
        .total_allowance
        .filter(|n| n.is_finite() && *n > 0.0 && *n <= UNLIMITED);
    if let Some(ratio) = tokens
        .used_ratio
        .filter(|n| n.is_finite() && *n >= -0.001 && *n <= 1.001)
    {
        let lagging = ratio <= 0.0 && used.unwrap_or(0.0) > 0.0 && allowance.is_some();
        let absent = ratio <= 0.0 && allowance.is_none();
        if !lagging && !absent {
            return Some(ratio.clamp(0.0, 1.0));
        }
    }
    Some(used? / allowance?)
}
fn allowance_reading(
    data: &[u8],
    plan: Option<&str>,
    account: AccountKey,
    now: Instant,
) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Usage>(data) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(period) = reply.usage else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let end = period.end_date.and_then(|date| date.date);
    let stated = period
        .start_date
        .and_then(|date| date.date)
        .zip(end)
        .map(|(start, end)| end.signed_duration_since(start).num_seconds())
        .filter(|seconds| *seconds > 0);
    let mut windows = vec![];
    for (id, scope, tokens) in [
        ("standard", "Standard", period.standard.as_ref()),
        ("premium", "Premium", period.premium.as_ref()),
    ] {
        let Some(tokens) = tokens else { continue };
        let Some(fraction) = fraction(tokens) else {
            continue;
        };
        let mut window = UsageWindow::new(
            format!("factory.{id}"),
            Kind::Monthly,
            fraction,
            stated.unwrap_or(30 * 86400),
            end,
        );
        window.scope = Some(scope.into());
        window.reports_length = stated.is_some();
        window.is_exhausted = fraction >= 1.0;
        windows.push(window);
    }
    if windows.is_empty() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan.map(str::to_owned);
    usage
}
fn usage_url(user_id: Option<&str>) -> Option<String> {
    let mut url = Url::parse(&format!("{BASE}/api/organization/subscription/usage")).ok()?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("useCache", "true");
        if let Some(user_id) = user_id {
            pairs.append_pair("userId", user_id);
        }
    }
    Some(url.into())
}

#[async_trait]
impl UsageProvider for Factory {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let key_account = ctx.account.clone();
        let me = match ctx
            .env
            .http
            .send(request(format!("{BASE}/api/app/auth/me"), key))
            .await
        {
            Err(reason) => return ProviderUsage::unavailable(key_account, reason),
            Ok(reply) => match profile_http::classify(reply, Unavailability::ApiKeyRefused) {
                Err(reason) => return ProviderUsage::unavailable(key_account, reason),
                Ok(body) => body,
            },
        };
        let (plan, user_id) = account(&me);
        if let Ok(reply) = ctx
            .env
            .http
            .send(request(format!("{BASE}/api/billing/limits"), key))
            .await
        {
            if let Ok(body) = profile_http::classify(reply, Unavailability::ApiKeyRefused) {
                if let Some(usage) = limits_reading(
                    &body,
                    plan.as_deref(),
                    key_account.clone(),
                    ctx.env.clock.now(),
                ) {
                    return usage;
                }
            }
        }
        let Some(url) = usage_url(user_id.as_deref()) else {
            return ProviderUsage::unavailable(key_account, Unavailability::ServerAddressRefused);
        };
        match ctx.env.http.send(request(url, key)).await {
            Err(reason) => ProviderUsage::unavailable(key_account, reason),
            Ok(reply) => match profile_http::classify(reply, Unavailability::ApiKeyRefused) {
                Err(reason) => ProviderUsage::unavailable(key_account, reason),
                Ok(body) => {
                    allowance_reading(&body, plan.as_deref(), key_account, ctx.env.clock.now())
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::Response;

    fn account_key() -> AccountKey {
        AccountKey::primary(ProviderId::Factory)
    }
    fn fixture_now() -> Instant {
        from_epoch_seconds(1_789_000_000.0).unwrap()
    }
    const AUTH_ME: &[u8] =
        include_bytes!("../../../../../Tests/PulseTests/Fixtures/factory-auth-me.json");
    const LIMITS: &[u8] =
        include_bytes!("../../../../../Tests/PulseTests/Fixtures/factory-billing-limits.json");
    const USAGE: &[u8] =
        include_bytes!("../../../../../Tests/PulseTests/Fixtures/factory-subscription-usage.json");

    // FactoryTests.account
    #[test]
    fn account_identity() {
        let identity = account(AUTH_ME);
        assert_eq!(identity.0.as_deref(), Some("Team"));
        assert_eq!(identity.1.as_deref(), Some("user_123"));
    }

    // FactoryTests.tier
    #[test]
    fn tier_fallback() {
        let tier_only = br#"{"organization":{"subscription":{"factoryTier":"enterprise"}}}"#;
        assert_eq!(account(tier_only).0.as_deref(), Some("Enterprise"));
        let unreadable = account(b"not json");
        assert!(unreadable.0.is_none() && unreadable.1.is_none());
    }

    // FactoryTests.tokenRateLimits
    #[test]
    fn token_rate_limits() {
        let usage = limits_reading(LIMITS, Some("Team"), account_key(), fixture_now()).unwrap();
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == account_key());
        assert_eq!(usage.plan.as_deref(), Some("Team"));
        let kinds: Vec<Kind> = usage.windows.iter().map(|w| w.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::FiveHour,
                Kind::Weekly,
                Kind::Monthly,
                Kind::FiveHour,
                Kind::Weekly,
                Kind::Monthly
            ]
        );
        let fractions: Vec<f64> = usage.windows.iter().map(|w| w.used_fraction).collect();
        assert_eq!(fractions, [0.12, 0.34, 0.56, 0.07, 0.08, 0.09]);
        let scopes: Vec<Option<&str>> = usage.windows.iter().map(|w| w.scope.as_deref()).collect();
        assert_eq!(
            scopes,
            [None, None, None, Some("Core"), Some("Core"), Some("Core")]
        );
        let ids: std::collections::BTreeSet<&str> =
            usage.windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids.len(), 6);
    }

    // FactoryTests.resets
    #[test]
    fn resets() {
        let usage = limits_reading(LIMITS, None, account_key(), fixture_now()).unwrap();
        assert_eq!(
            usage.windows[0].resets_at,
            Some(fixture_now() + TimeDelta::seconds(3600))
        );
        assert_eq!(
            usage.windows[1].resets_at,
            Some(from_epoch_seconds(1_790_000_000.0).unwrap())
        );
        assert_eq!(usage.windows[2].resets_at, iso_date("2026-10-20T00:00:00Z"));
        let reports: Vec<bool> = usage.windows.iter().map(|w| w.reports_length).collect();
        assert_eq!(reports, [true, true, false, true, true, false]);
    }

    // FactoryTests.extraUsage
    #[test]
    fn extra_usage_balance() {
        let usage = limits_reading(LIMITS, None, account_key(), fixture_now()).unwrap();
        assert!(
            usage.credit_remaining
                == Some(CreditAmount {
                    amount: 25.0,
                    currency: "USD".into()
                })
        );
        assert!(usage.has_balance);
    }

    // FactoryTests.noExtraUsage
    #[test]
    fn no_extra_usage() {
        let json = r#"{"usesTokenRateLimitsBilling":true,"extraUsageBalanceCents":0,"extraUsageAllowed":false,"limits":{"standard":{"fiveHour":{"usedPercent":40,"secondsRemaining":60}}}}"#;
        let usage = limits_reading(json.as_bytes(), None, account_key(), fixture_now()).unwrap();
        assert!(!usage.has_balance);
        assert!(usage.credit_remaining.is_none());
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.used_fraction)
                .collect::<Vec<_>>(),
            [0.4]
        );
    }

    // FactoryTests.endedWindow
    #[test]
    fn ended_window() {
        let json = r#"{"usesTokenRateLimitsBilling":true,"limits":{"standard":{"fiveHour":{"usedPercent":80,"windowEnd":1700000000},"weekly":{"usedPercent":30,"secondsRemaining":86400}}}}"#;
        let usage = limits_reading(json.as_bytes(), None, account_key(), fixture_now()).unwrap();
        let kinds: Vec<Kind> = usage.windows.iter().map(|w| w.kind).collect();
        assert_eq!(kinds, [Kind::Weekly]);
    }

    // FactoryTests.emptyCore
    #[test]
    fn empty_core() {
        let json = r#"{"usesTokenRateLimitsBilling":true,"limits":{"standard":{"weekly":{"usedPercent":30,"secondsRemaining":86400}},"core":{"fiveHour":{"usedPercent":0},"weekly":{"usedPercent":0},"monthly":{"usedPercent":0}}}}"#;
        let usage = limits_reading(json.as_bytes(), None, account_key(), fixture_now()).unwrap();
        assert!(usage.windows.iter().all(|w| w.scope.is_none()));
    }

    // FactoryTests.exhausted
    #[test]
    fn exhausted() {
        let json = r#"{"usesTokenRateLimitsBilling":true,"limits":{"standard":{"fiveHour":{"usedPercent":100,"secondsRemaining":600}}}}"#;
        let usage = limits_reading(json.as_bytes(), None, account_key(), fixture_now()).unwrap();
        assert_eq!(usage.windows.first().map(|w| w.is_exhausted), Some(true));
    }

    // FactoryTests.notOnTokenRateLimits
    #[test]
    fn not_on_token_rate_limits() {
        for json in [
            r#"{"usesTokenRateLimitsBilling":false,"limits":{"standard":{"weekly":{"usedPercent":3}}}}"#,
            r#"{"usesTokenRateLimitsBilling":true}"#,
            r#"{"extraUsageBalanceCents":0}"#,
            "not json",
        ] {
            assert!(limits_reading(json.as_bytes(), None, account_key(), fixture_now()).is_none());
        }
    }

    // FactoryTests.noFigures
    #[test]
    fn no_figures() {
        let json = r#"{"usesTokenRateLimitsBilling":true,"limits":{"standard":{"fiveHour":{"usedPercent":-5,"secondsRemaining":60},"weekly":{"secondsRemaining":60}}}}"#;
        let usage = limits_reading(json.as_bytes(), None, account_key(), fixture_now()).unwrap();
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // FactoryTests.allowances
    #[test]
    fn allowances() {
        let usage = allowance_reading(USAGE, Some("Team"), account_key(), fixture_now());
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("Team"));
        let scopes: Vec<Option<&str>> = usage.windows.iter().map(|w| w.scope.as_deref()).collect();
        assert_eq!(scopes, [Some("Standard"), Some("Premium")]);
        let fractions: Vec<f64> = usage.windows.iter().map(|w| w.used_fraction).collect();
        assert_eq!(fractions, [0.1, 0.2]);
        assert!(usage.windows.iter().all(|w| w.kind == Kind::Monthly));
        assert_eq!(
            usage.windows[0].resets_at,
            Some(from_epoch_seconds(1_702_592_000.0).unwrap())
        );
        assert_eq!(usage.windows[0].window_seconds, 30 * 86400);
        assert!(usage.windows[0].reports_length);
    }

    // FactoryTests.noStart
    #[test]
    fn no_start() {
        let json = br#"{"usage":{"endDate":1702592000000,"standard":{"usedRatio":0.5}}}"#;
        let usage = allowance_reading(json, None, account_key(), fixture_now());
        let window = usage.windows.first();
        assert_eq!(window.map(|w| w.used_fraction), Some(0.5));
        assert_eq!(window.map(|w| w.reports_length), Some(false));
    }

    // FactoryTests.laggingRatio
    #[test]
    fn lagging_ratio() {
        let json = br#"{"usage":{"standard":{"userTokens":5000000,"totalAllowance":20000000,"usedRatio":0}}}"#;
        let usage = allowance_reading(json, None, account_key(), fixture_now());
        assert_eq!(usage.windows.first().map(|w| w.used_fraction), Some(0.25));
    }

    // FactoryTests.ratioOutOfScale
    #[test]
    fn ratio_out_of_scale() {
        let counted =
            br#"{"usage":{"standard":{"userTokens":50,"totalAllowance":100,"usedRatio":1.5}}}"#;
        let usage = allowance_reading(counted, None, account_key(), fixture_now());
        assert_eq!(usage.windows.first().map(|w| w.used_fraction), Some(0.5));
        let guessed =
            br#"{"usage":{"standard":{"userTokens":0,"totalAllowance":0,"usedRatio":10.0}}}"#;
        let usage = allowance_reading(guessed, None, account_key(), fixture_now());
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // FactoryTests.unlimited
    #[test]
    fn unlimited() {
        let json =
            br#"{"usage":{"standard":{"userTokens":50000000,"totalAllowance":2000000000000}}}"#;
        let usage = allowance_reading(json, None, account_key(), fixture_now());
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // FactoryTests.absentPool
    #[test]
    fn absent_pool() {
        let json = br#"{"usage":{"standard":{"usedRatio":0.3},"premium":{"userTokens":0,"totalAllowance":0,"usedRatio":0}}}"#;
        let usage = allowance_reading(json, None, account_key(), fixture_now());
        let scopes: Vec<Option<&str>> = usage.windows.iter().map(|w| w.scope.as_deref()).collect();
        assert_eq!(scopes, [Some("Standard")]);
    }

    // FactoryTests.unreadable
    #[test]
    fn unreadable() {
        for json in ["not json", "{}", r#"{"usage":null}"#] {
            let usage = allowance_reading(json.as_bytes(), None, account_key(), fixture_now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // FactoryTests.statuses
    #[test]
    fn statuses() {
        for (status, reason) in [
            (401, Unavailability::ApiKeyRefused),
            (403, Unavailability::ApiKeyRefused),
            (429, Unavailability::RateLimited),
            (500, Unavailability::ServerError),
            (404, Unavailability::ServerError),
        ] {
            let reply = Response {
                status,
                headers: Default::default(),
                body: vec![],
            };
            assert_eq!(
                profile_http::classify(reply, Unavailability::ApiKeyRefused).err(),
                Some(reason)
            );
        }
    }
}

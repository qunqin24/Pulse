use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use serde::Deserialize;

pub struct Neuralwatt;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Neuralwatt,
    display_name: "Neuralwatt",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "neuralwatt",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://api.neuralwatt.com/v1/quota";

#[derive(Deserialize)]
struct Reply {
    balance: Option<Balance>,
    subscription: Option<Subscription>,
    key: Option<Key>,
}

#[derive(Deserialize)]
struct Balance {
    #[serde(rename = "credits_remaining_usd", alias = "creditsRemainingUsd")]
    credits_remaining_usd: Option<f64>,
    #[serde(rename = "total_credits_usd", alias = "totalCreditsUsd")]
    total_credits_usd: Option<f64>,
    #[serde(rename = "credits_used_usd", alias = "creditsUsedUsd")]
    credits_used_usd: Option<f64>,
}

#[derive(Deserialize)]
struct Subscription {
    plan: Option<String>,
    #[serde(rename = "billing_interval", alias = "billingInterval")]
    billing_interval: Option<String>,
    #[serde(rename = "current_period_start", alias = "currentPeriodStart")]
    current_period_start: Option<String>,
    #[serde(rename = "current_period_end", alias = "currentPeriodEnd")]
    current_period_end: Option<String>,
    #[serde(rename = "kwh_included", alias = "kwhIncluded")]
    kwh_included: Option<f64>,
    #[serde(rename = "kwh_used", alias = "kwhUsed")]
    kwh_used: Option<f64>,
    #[serde(rename = "kwh_remaining", alias = "kwhRemaining")]
    kwh_remaining: Option<f64>,
}

#[derive(Deserialize)]
struct Key {
    allowance: Option<Allowance>,
}

#[derive(Deserialize)]
struct Allowance {
    #[serde(rename = "limit_usd", alias = "limitUsd")]
    limit_usd: Option<f64>,
    #[serde(rename = "spent_usd", alias = "spentUsd")]
    spent_usd: Option<f64>,
    period: Option<String>,
}

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|s| !s.is_empty())?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.to_utc())
}

fn trim_spaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c == ' '
            || c == '\t'
            || c == '\u{00A0}'
            || c == '\u{1680}'
            || ('\u{2000}'..='\u{200A}').contains(&c)
            || c == '\u{202F}'
            || c == '\u{205F}'
            || c == '\u{3000}'
    })
}

fn non_negative(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value >= 0.0)
}

fn positive(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value > 0.0)
}

fn capitalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = true;
        }
    }
    out
}

fn plan(plan: Option<&str>) -> Option<String> {
    let plan = trim_spaces(plan?);
    if plan.is_empty() {
        return None;
    }
    Some(capitalize(&plan.replace('_', " ")))
}

fn allowance(subscription: &Subscription) -> Option<UsageWindow> {
    let used = non_negative(subscription.kwh_used)?;
    let included = positive(subscription.kwh_included).or_else(|| {
        non_negative(subscription.kwh_remaining)
            .and_then(|remaining| positive(Some(used + remaining)))
    })?;
    let start = parse_date(subscription.current_period_start.as_deref());
    let end = parse_date(subscription.current_period_end.as_deref());
    let stated = start
        .zip(end)
        .map(|(start, end)| (end - start).num_seconds())
        .filter(|seconds| *seconds > 0);
    let kind = match subscription
        .billing_interval
        .as_deref()
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("month") | Some("monthly") => Kind::Monthly,
        _ => match stated {
            Some(seconds) => Kind::Other { seconds },
            None => Kind::Credits,
        },
    };
    let fraction = used / included;
    let mut window = UsageWindow::new(
        "neuralwatt.subscription",
        kind,
        fraction,
        stated.unwrap_or(30 * 86_400),
        end,
    );
    window.reports_length = stated.is_some();
    window.is_exhausted = fraction >= 1.0;
    Some(window)
}

fn key_allowance(allowance: &Allowance) -> Option<UsageWindow> {
    let spent = non_negative(allowance.spent_usd)?;
    let limit = positive(allowance.limit_usd)?;
    let (seconds, stated) = match allowance
        .period
        .as_deref()
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("daily") | Some("day") => (86_400, true),
        Some("weekly") | Some("week") => (7 * 86_400, true),
        _ => (30 * 86_400, false),
    };
    let fraction = spent / limit;
    let mut window = UsageWindow::new(
        "neuralwatt.key_allowance",
        Kind::Spend,
        fraction,
        seconds,
        None,
    );
    window.reports_length = stated;
    window.is_exhausted = fraction >= 1.0;
    Some(window)
}

fn remaining(balance: &Balance) -> Option<f64> {
    if let Some(remaining) = non_negative(balance.credits_remaining_usd) {
        return Some(remaining);
    }
    let total = non_negative(balance.total_credits_usd)?;
    let used = non_negative(balance.credits_used_usd)?;
    Some((total - used).max(0.0))
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(body) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(balance) = reply.balance.as_ref() else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let mut windows = Vec::new();
    if let Some(subscription) = reply.subscription.as_ref() {
        if let Some(window) = allowance(subscription) {
            windows.push(window);
        }
    }
    if let Some(allowance) = reply.key.as_ref().and_then(|key| key.allowance.as_ref()) {
        if let Some(window) = key_allowance(allowance) {
            windows.push(window);
        }
    }
    let prepaid = remaining(balance);
    if windows.is_empty() && prepaid.is_none() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan(reply.subscription.as_ref().and_then(|s| s.plan.as_deref()));
    if let Some(amount) = prepaid {
        usage.credit_remaining = Some(CreditAmount {
            amount,
            currency: "USD".into(),
        });
        usage.has_balance = true;
    }
    usage
}

#[async_trait]
impl UsageProvider for Neuralwatt {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let result = ctx
            .env
            .http
            .send(profile_http::bearer(ENDPOINT, key))
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused));
        match result {
            Ok(body) => reading(&body, ctx.account, ctx.env.clock.now()),
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> AccountKey {
        AccountKey::primary(ProviderId::Neuralwatt)
    }

    fn at() -> Instant {
        chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap_or_default()
    }

    // NeuralwattTests.quota
    #[test]
    fn quota() {
        let body = br#"{"snapshot_at":"2026-09-20T12:00:00Z","balance":{"credits_remaining_usd":51,"total_credits_usd":77.04,"credits_used_usd":26.04,"accounting_method":"energy"},"subscription":{"plan":"pro","status":"active","billing_interval":"month","auto_renew":true,"current_period_start":"2026-09-10T00:00:00Z","current_period_end":"2026-10-10T00:00:00Z","kwh_included":10,"kwh_used":2.5,"kwh_remaining":7.5,"in_overage":false},"key":{"name":"fixture","allowance":{"limit_usd":40,"spent_usd":10,"remaining_usd":30,"period":"monthly","blocked":false}},"limits":{"rate_limit_tier":"standard"},"usage":{"current_month":{"cost_usd":12.34,"energy_kwh":0.25,"requests":10,"tokens":1000}}}"#;
        let usage = reading(body, key(), at());
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("Pro"));
        assert_eq!(
            usage
                .credit_remaining
                .as_ref()
                .map(|credit| (credit.amount, credit.currency.as_str())),
            Some((51.0, "USD"))
        );
        assert!(usage.has_balance);
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Monthly, Kind::Spend]
        );
        let subscription = &usage.windows[0];
        assert_eq!(subscription.used_fraction, 0.25);
        assert!(subscription.reports_length);
        assert_eq!(subscription.window_seconds, 30 * 86_400);
        assert_eq!(
            subscription.resets_at,
            parse_date(Some("2026-10-10T00:00:00Z"))
        );
        let allowance = &usage.windows[1];
        assert_eq!(allowance.used_fraction, 0.25);
        assert!(!allowance.reports_length);
    }

    // NeuralwattTests.prepaidOnly
    #[test]
    fn prepaid_only() {
        let body =
            br#"{"balance":{"credits_remaining_usd":0,"total_credits_usd":0},"subscription":null}"#;
        let usage = reading(body, key(), at());
        assert_eq!(usage.state, State::Live);
        assert!(usage.windows.is_empty());
        assert_eq!(
            usage
                .credit_remaining
                .as_ref()
                .map(|credit| (credit.amount, credit.currency.as_str())),
            Some((0.0, "USD"))
        );
        assert!(usage.has_balance);
    }

    // NeuralwattTests.derivedAllowance
    #[test]
    fn derived_allowance() {
        let body = br#"{"balance":{"credits_used_usd":2,"total_credits_usd":10},"subscription":{"kwh_used":1,"kwh_remaining":3}}"#;
        let usage = reading(body, key(), at());
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.25]
        );
        let window = &usage.windows[0];
        assert_eq!(window.kind, Kind::Credits);
        assert!(!window.reports_length);
        assert_eq!(
            usage
                .credit_remaining
                .as_ref()
                .map(|credit| (credit.amount, credit.currency.as_str())),
            Some((8.0, "USD"))
        );
    }

    // NeuralwattTests.noFigures
    #[test]
    fn no_figures() {
        let body = br#"{"balance":{"accounting_method":"energy"},"subscription":{"kwh_included":0,"kwh_used":1},"key":{"allowance":{"blocked":true,"limit_usd":0}}}"#;
        assert_eq!(
            reading(body, key(), at()).state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // NeuralwattTests.unreadable
    #[test]
    fn unreadable() {
        for body in [
            &br#"{"subscription":{"kwh_included":10,"kwh_used":1}}"#[..],
            &br#"{"balance":{"credits_remaining_usd":"51"}}"#[..],
            &b"not json"[..],
        ] {
            assert_eq!(
                reading(body, key(), at()).state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    #[test]
    fn capitalizes_plan_names() {
        assert_eq!(plan(Some(" pro_plus ")).as_deref(), Some("Pro Plus"));
        assert_eq!(plan(Some("ENTERPRISE")), Some("Enterprise".into()));
        assert_eq!(plan(Some("  ")), None);
    }

    #[test]
    fn key_allowance_periods() {
        let daily = key_allowance(&Allowance {
            limit_usd: Some(40.0),
            spent_usd: Some(10.0),
            period: Some("daily".into()),
        });
        assert_eq!(daily.as_ref().map(|w| w.window_seconds), Some(86_400));
        assert_eq!(daily.as_ref().map(|w| w.reports_length), Some(true));
        let weekly = key_allowance(&Allowance {
            limit_usd: Some(40.0),
            spent_usd: Some(10.0),
            period: Some("week".into()),
        });
        assert_eq!(weekly.as_ref().map(|w| w.window_seconds), Some(7 * 86_400));
    }
}

use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use serde::Deserialize;

pub struct ZenMux;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::ZenMux,
    display_name: "ZenMux",
    billing: Billing::Subscription,
    icon_resource: "zenmux",
    brand_colour: None,
    credential: Credential::ApiKey { optional: false },
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "zenmux",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const SUBSCRIPTION_ENDPOINT: &str = "https://zenmux.ai/api/v1/management/subscription/detail";
const BALANCE_ENDPOINT: &str = "https://zenmux.ai/api/v1/management/payg/balance";

#[derive(Deserialize)]
struct Envelope<Payload> {
    success: Option<bool>,
    data: Option<Payload>,
}
#[derive(Deserialize)]
struct Subscription {
    plan: Option<Plan>,
    quota_5_hour: Option<Quota>,
    quota_7_day: Option<Quota>,
}
#[derive(Deserialize)]
struct Plan {
    tier: Option<String>,
}
#[derive(Deserialize)]
struct Quota {
    usage_percentage: Option<f64>,
    resets_at: Option<String>,
}
#[derive(Deserialize)]
struct Balance {
    currency: Option<String>,
    total_credits: Option<f64>,
}
fn date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|s| !s.is_empty())?;
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}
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
fn plan(tier: Option<&str>) -> Option<String> {
    let tier = trimmed(tier?);
    if tier.is_empty() {
        return None;
    }
    let mut chars = tier.chars();
    let first = chars.next()?;
    Some(
        first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect(),
    )
}
fn balance(from: &[u8]) -> Option<CreditAmount> {
    let Ok(reply) = serde_json::from_slice::<Envelope<Balance>>(from) else {
        return None;
    };
    if reply.success != Some(true) {
        return None;
    }
    let data = reply.data?;
    let amount = data.total_credits.filter(|n| n.is_finite())?;
    let currency = trimmed(data.currency.as_deref()?).to_uppercase();
    if currency.chars().count() != 3 {
        return None;
    }
    Some(CreditAmount { amount, currency })
}
fn reading(
    data: &[u8],
    balance_data: Option<&[u8]>,
    account: AccountKey,
    now: Instant,
) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Envelope<Subscription>>(data) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    if reply.success != Some(true) {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    }
    let Some(detail) = reply.data else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let named = [
        (
            "five_hour",
            detail.quota_5_hour.as_ref(),
            Kind::FiveHour,
            5 * 3600,
        ),
        (
            "seven_day",
            detail.quota_7_day.as_ref(),
            Kind::Weekly,
            7 * 86400,
        ),
    ];
    let mut windows = vec![];
    for (id, quota, kind, seconds) in named {
        let Some(fraction) = quota.and_then(|q| q.usage_percentage) else {
            continue;
        };
        if !fraction.is_finite() || fraction < 0.0 {
            continue;
        }
        let mut window = UsageWindow::new(
            format!("zenmux.{id}"),
            kind,
            fraction,
            seconds,
            date(quota.and_then(|q| q.resets_at.as_deref())),
        );
        window.reports_length = true;
        window.is_exhausted = fraction >= 1.0;
        windows.push(window);
    }
    let payg = balance_data.and_then(balance);
    if windows.is_empty() && payg.is_none() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan(detail.plan.as_ref().and_then(|p| p.tier.as_deref()));
    usage.has_balance = payg.is_some();
    usage.credit_remaining = payg;
    usage
}

#[async_trait]
impl UsageProvider for ZenMux {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let subscription = match ctx
            .env
            .http
            .send(profile_http::bearer(SUBSCRIPTION_ENDPOINT, key))
            .await
        {
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
            Ok(reply) => match profile_http::classify(reply, Unavailability::ApiKeyRefused) {
                Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
                Ok(body) => body,
            },
        };
        let balance = match ctx
            .env
            .http
            .send(profile_http::bearer(BALANCE_ENDPOINT, key))
            .await
        {
            Err(_) => None,
            Ok(reply) => profile_http::classify(reply, Unavailability::ApiKeyRefused).ok(),
        };
        reading(
            &subscription,
            balance.as_deref(),
            ctx.account,
            ctx.env.clock.now(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::ZenMux)
    }
    fn now() -> Instant {
        DateTime::parse_from_rfc3339("2026-06-20T08:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }
    const SUBSCRIPTION: &[u8] =
        include_bytes!("../../../../../Tests/PulseTests/Fixtures/zenmux-subscription-detail.json");
    const BALANCE: &[u8] =
        include_bytes!("../../../../../Tests/PulseTests/Fixtures/zenmux-payg-balance.json");

    // ZenMuxTests.quotas
    #[test]
    fn quotas() {
        let usage = reading(SUBSCRIPTION, None, account(), now());
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == account());
        let kinds: Vec<Kind> = usage.windows.iter().map(|w| w.kind).collect();
        assert_eq!(kinds, [Kind::FiveHour, Kind::Weekly]);
        let fractions: Vec<f64> = usage.windows.iter().map(|w| w.used_fraction).collect();
        assert_eq!(fractions, [0.0715, 0.0673]);
        assert!(usage.windows.iter().all(|w| w.reports_length));
        assert_eq!(
            usage.windows[0].resets_at,
            Some(
                DateTime::parse_from_rfc3339("2026-03-24T08:35:09.000Z")
                    .unwrap()
                    .with_timezone(&Utc)
            )
        );
        assert_eq!(usage.plan.as_deref(), Some("Ultra"));
        assert_eq!(usage.windows.len(), 2);
        assert!(!usage.has_balance);
    }

    // ZenMuxTests.balance
    #[test]
    fn balance_reading() {
        let usage = reading(SUBSCRIPTION, Some(BALANCE), account(), now());
        assert!(
            usage.credit_remaining
                == Some(CreditAmount {
                    amount: 482.74,
                    currency: "USD".into()
                })
        );
        assert!(usage.has_balance);
    }

    // ZenMuxTests.balanceEdges
    #[test]
    fn balance_edges() {
        let overdue = br#"{"success":true,"data":{"currency":"usd","total_credits":-12.34}}"#;
        assert!(
            balance(overdue)
                == Some(CreditAmount {
                    amount: -12.34,
                    currency: "USD".into()
                })
        );
        for json in [
            r#"{"success":false,"data":{"currency":"usd","total_credits":1}}"#,
            r#"{"success":true,"data":{"total_credits":1}}"#,
            "not json",
        ] {
            assert!(balance(json.as_bytes()).is_none());
        }
    }

    // ZenMuxTests.unreadable(json:)
    #[test]
    fn unreadable() {
        for json in [
            r#"{"success":false,"data":{}}"#,
            r#"{"data":{"quota_5_hour":{"usage_percentage":0.1}}}"#,
            r#"{"success":true}"#,
            "not json",
        ] {
            let usage = reading(json.as_bytes(), None, account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // ZenMuxTests.noFigures
    #[test]
    fn no_figures() {
        let json = br#"{"success":true,"data":{"quota_5_hour":{"usage_percentage":-0.2},"quota_7_day":{"max_flows":10}}}"#;
        let usage = reading(json, None, account(), now());
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // ZenMuxTests.overQuota
    #[test]
    fn over_quota() {
        let json = br#"{"success":true,"data":{"quota_5_hour":{"usage_percentage":1.05}}}"#;
        let usage = reading(json, None, account(), now());
        assert_eq!(usage.windows.first().map(|w| w.used_fraction), Some(1.05));
        assert_eq!(usage.windows.first().map(|w| w.is_exhausted), Some(true));
    }
}

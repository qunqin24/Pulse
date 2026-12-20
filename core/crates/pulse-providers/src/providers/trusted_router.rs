use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, Amounts, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use serde::Deserialize;

pub struct TrustedRouter;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::TrustedRouter,
    display_name: "TrustedRouter",
    billing: Billing::Api,
    icon_resource: "extension",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "trustedrouter",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://api.trustedrouter.com/v1/key";

#[derive(Deserialize)]
struct Reply {
    data: Option<Key>,
}

#[derive(Deserialize)]
struct Key {
    #[serde(rename = "limit_microdollars")]
    limit: Option<i64>,
    #[serde(rename = "limit_remaining_microdollars")]
    limit_remaining: Option<i64>,
    #[serde(rename = "limit_daily_microdollars")]
    daily: Option<i64>,
    #[serde(rename = "limit_daily_remaining_microdollars")]
    daily_remaining: Option<i64>,
    #[serde(rename = "limit_daily_resets_at")]
    daily_resets_at: Option<String>,
    #[serde(rename = "limit_weekly_microdollars")]
    weekly: Option<i64>,
    #[serde(rename = "limit_weekly_remaining_microdollars")]
    weekly_remaining: Option<i64>,
    #[serde(rename = "limit_weekly_resets_at")]
    weekly_resets_at: Option<String>,
    #[serde(rename = "limit_monthly_microdollars")]
    monthly: Option<i64>,
    #[serde(rename = "limit_monthly_remaining_microdollars")]
    monthly_remaining: Option<i64>,
    #[serde(rename = "limit_monthly_resets_at")]
    monthly_resets_at: Option<String>,
    #[serde(rename = "budget_alert_only")]
    budget_alert_only: Option<bool>,
}

struct Row<'a> {
    id: &'a str,
    kind: Kind,
    limit: Option<i64>,
    remaining: Option<i64>,
    seconds: i64,
    reports_length: bool,
    resets_at: Option<Instant>,
    enforced: bool,
}

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|s| !s.is_empty())?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.to_utc())
}

fn dollars(microdollars: i64) -> f64 {
    microdollars as f64 / 1_000_000.0
}

fn window(row: &Row<'_>) -> Option<UsageWindow> {
    let limit = row.limit.filter(|limit| *limit > 0)?;
    let remaining = row.remaining?;
    let left = remaining.min(limit);
    let used = limit - left;
    let mut window = UsageWindow::new(
        row.id,
        row.kind,
        used as f64 / limit as f64,
        row.seconds,
        row.resets_at,
    );
    window.reports_length = row.reports_length;
    window.is_exhausted = row.enforced && left == 0;
    window.reports_exhaustion = true;
    window.amounts = Some(Amounts {
        used: dollars(used),
        remaining: Some(dollars(left)),
        limit: dollars(limit),
        currency: Some("USD".into()),
    });
    Some(window)
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(body) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(key) = reply.data else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let figures = [
        key.limit,
        key.limit_remaining,
        key.daily,
        key.daily_remaining,
        key.weekly,
        key.weekly_remaining,
        key.monthly,
        key.monthly_remaining,
    ];
    if figures.iter().flatten().any(|value| *value < 0) {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    }
    if key.limit.is_none() != key.limit_remaining.is_none() {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    }
    let enforced = key.budget_alert_only != Some(true);
    let rows = [
        Row {
            id: "trustedRouter.limit",
            kind: Kind::Spend,
            limit: key.limit,
            remaining: key.limit_remaining,
            seconds: 30 * 86_400,
            reports_length: false,
            resets_at: None,
            enforced,
        },
        Row {
            id: "trustedRouter.daily",
            kind: Kind::Daily,
            limit: key.daily,
            remaining: key.daily_remaining,
            seconds: 86_400,
            reports_length: true,
            resets_at: parse_date(key.daily_resets_at.as_deref()),
            enforced,
        },
        Row {
            id: "trustedRouter.weekly",
            kind: Kind::Weekly,
            limit: key.weekly,
            remaining: key.weekly_remaining,
            seconds: 7 * 86_400,
            reports_length: true,
            resets_at: parse_date(key.weekly_resets_at.as_deref()),
            enforced,
        },
        Row {
            id: "trustedRouter.monthly",
            kind: Kind::Monthly,
            limit: key.monthly,
            remaining: key.monthly_remaining,
            seconds: 30 * 86_400,
            reports_length: false,
            resets_at: parse_date(key.monthly_resets_at.as_deref()),
            enforced,
        },
    ];
    let windows: Vec<UsageWindow> = rows.iter().filter_map(window).collect();
    if windows.is_empty() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage
}

#[async_trait]
impl UsageProvider for TrustedRouter {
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
        AccountKey::primary(ProviderId::TrustedRouter)
    }

    fn at() -> Instant {
        chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap_or_default()
    }

    // TrustedRouterTests.limits
    #[test]
    fn limits() {
        let body =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/trustedrouter-key.json");
        let usage = reading(body, key(), at());
        assert_eq!(usage.state, State::Live);
        assert!(!usage.has_balance);
        assert!(usage.credit_remaining.is_none());
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                "trustedRouter.limit",
                "trustedRouter.daily",
                "trustedRouter.monthly"
            ]
        );
        let overall = &usage.windows[0];
        assert_eq!(overall.kind, Kind::Spend);
        assert_eq!(overall.used_fraction, 0.25);
        assert!(!overall.reports_length);
        assert_eq!(overall.resets_at, None);
        assert!(!overall.is_exhausted);
        let amounts = overall.amounts.as_ref();
        assert_eq!(
            amounts.map(|a| (a.used, a.remaining, a.limit, a.currency.as_deref())),
            Some((12.5, Some(37.5), 50.0, Some("USD")))
        );
        let daily = &usage.windows[1];
        assert_eq!(daily.kind, Kind::Daily);
        assert_eq!(daily.used_fraction, 0.75);
        assert!(daily.reports_length);
        assert_eq!(daily.resets_at, parse_date(Some("2026-12-01T00:00:00Z")));
        let amounts = daily.amounts.as_ref();
        assert_eq!(
            amounts.map(|a| (a.used, a.remaining, a.limit)),
            Some((3.75, Some(1.25), 5.0))
        );
        let monthly = &usage.windows[2];
        assert_eq!(monthly.kind, Kind::Monthly);
        assert!(!monthly.reports_length);
        assert_eq!(monthly.used_fraction, 0.125);
    }

    // TrustedRouterTests.unlimited
    #[test]
    fn unlimited() {
        let body = include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/trustedrouter-key-unlimited.json"
        );
        assert_eq!(
            reading(body, key(), at()).state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // TrustedRouterTests.zeroRemaining, ExhaustionVerdictTests.trustedRouterEnforced
    #[test]
    fn zero_remaining() {
        let body = br#"{"data":{"limit_microdollars":10000000,"limit_remaining_microdollars":0,"budget_alert_only":false}}"#;
        let usage = reading(body, key(), at());
        let window = &usage.windows[0];
        assert_eq!(window.used_fraction, 1.0);
        assert!(window.is_exhausted);
        let amounts = window.amounts.as_ref();
        assert_eq!(
            amounts.map(|a| (a.used, a.remaining, a.limit)),
            Some((10.0, Some(0.0), 10.0))
        );
        assert!(window.reports_exhaustion);
    }

    // TrustedRouterTests.alertOnly, ExhaustionVerdictTests.trustedRouterAlertOnly
    #[test]
    fn alert_only() {
        let body = br#"{"data":{"limit_microdollars":10000000,"limit_remaining_microdollars":0,"budget_alert_only":true}}"#;
        let usage = reading(body, key(), at());
        let window = &usage.windows[0];
        assert_eq!(window.used_fraction, 1.0);
        assert!(!window.is_exhausted);
        assert!(window.reports_exhaustion);
    }

    // TrustedRouterTests.leftOff
    #[test]
    fn left_off() {
        let body = br#"{"data":{"limit_microdollars":0,"limit_remaining_microdollars":0,"limit_weekly_microdollars":2000000,"limit_weekly_remaining_microdollars":null}}"#;
        assert_eq!(
            reading(body, key(), at()).state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // TrustedRouterTests.unreadable
    #[test]
    fn unreadable() {
        for body in [
            &b"not json"[..],
            &b"{}"[..],
            &br#"{"data":null}"#[..],
            &br#"{"data":{"limit_microdollars":1.5,"limit_remaining_microdollars":1}}"#[..],
            &br#"{"data":{"limit_microdollars":"10","limit_remaining_microdollars":1}}"#[..],
            &br#"{"data":{"limit_microdollars":10,"limit_remaining_microdollars":-1}}"#[..],
            &br#"{"data":{"limit_microdollars":10}}"#[..],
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
    fn remaining_above_limit_is_no_usage() {
        let body = br#"{"data":{"limit_daily_microdollars":5000000,"limit_daily_remaining_microdollars":8000000}}"#;
        let usage = reading(body, key(), at());
        let window = &usage.windows[0];
        assert_eq!(window.used_fraction, 0.0);
        assert_eq!(dollars(1_500_000), 1.5);
    }
}

use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;

pub struct Augment;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Augment,
    display_name: "Augment Code",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::SessionCookie {
        host: "app.augmentcode.com",
        cookies: &["_session", "web_rpc_proxy_session"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "augment",
    discovery_paths: &[".augment"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

fn is_space(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
            ))
}

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|s| !s.is_empty())?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|d| d.to_utc())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Credits {
    usage_units_consumed_this_billing_cycle: Option<f64>,
    usage_units_available: Option<f64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Subscription {
    plan_name: Option<String>,
    billing_period_end: Option<String>,
}

fn reading(
    credits: &[u8],
    subscription: Option<&[u8]>,
    account: pulse_model::AccountKey,
    now: Instant,
) -> ProviderUsage {
    let object: serde_json::Value = match serde_json::from_slice::<serde_json::Value>(credits) {
        Ok(value) if value.is_object() => value,
        _ => return ProviderUsage::unavailable(account, Unavailability::UnreadableReply),
    };
    let _ = object;
    let reply: Credits = match serde_json::from_slice(credits) {
        Ok(value) => value,
        Err(_) => return ProviderUsage::unavailable(account, Unavailability::UnreadableReply),
    };
    let about: Option<Subscription> =
        subscription.and_then(|data| serde_json::from_slice(data).ok());
    let plan = about
        .as_ref()
        .and_then(|s| s.plan_name.as_deref())
        .map(|name| name.trim_matches(is_space))
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    let (Some(used), Some(available)) = (
        reply.usage_units_consumed_this_billing_cycle,
        reply.usage_units_available,
    ) else {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    };
    if !used.is_finite() || used < 0.0 || !available.is_finite() || available <= 0.0 {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut window = UsageWindow::new(
        "augment.credits",
        Kind::Credits,
        used / available,
        30 * 86_400,
        parse_date(about.as_ref().and_then(|s| s.billing_period_end.as_deref())),
    );
    window.reports_length = false;
    window.is_exhausted = used >= available;
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = vec![window];
    usage.plan = plan;
    usage
}

fn request(path: &str, cookies: &str) -> Request {
    let mut request = Request::get(format!("https://app.augmentcode.com/{path}"));
    request.headers.insert("Cookie".into(), cookies.into());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request
}

async fn data(
    ctx: &FetchContext<'_>,
    path: &str,
    cookies: &str,
) -> Result<Vec<u8>, Unavailability> {
    let reply = ctx
        .env
        .http
        .send(request(path, cookies))
        .await
        .map_err(|_| Unavailability::Unreachable)?;
    profile_http::classify(reply, Unavailability::SessionExpired)
}

#[async_trait]
impl UsageProvider for Augment {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookies) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let credits = match data(&ctx, "api/credits", cookies).await {
            Ok(data) => data,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let subscription = data(&ctx, "api/subscription", cookies).await.ok();
        reading(
            &credits,
            subscription.as_deref(),
            ctx.account,
            ctx.env.clock.now(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::AccountKey;

    const CREDITS: &[u8] =
        include_bytes!("../../../../../Tests/PulseTests/Fixtures/augment-credits.json");
    const SUBSCRIPTION: &[u8] =
        include_bytes!("../../../../../Tests/PulseTests/Fixtures/augment-subscription.json");
    const NOW: &str = "2026-12-20T08:00:00.000Z";

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::Augment)
    }
    fn now() -> Instant {
        chrono::DateTime::parse_from_rfc3339(NOW)
            .expect("date")
            .to_utc()
    }

    // AugmentTests.credits, AugmentTests.noSubscription
    #[test]
    fn credits_and_subscription() {
        let usage = reading(CREDITS, Some(SUBSCRIPTION), account(), now());
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("Max"));
        assert_eq!(usage.windows.len(), 1);
        let window = usage.windows.first().expect("window");
        assert_eq!(window.kind, Kind::Credits);
        assert_eq!(window.used_fraction, 130_946.0 / 450_000.0);
        assert_eq!(window.resets_at, parse_date(Some("2026-06-09T00:00:00Z")));
        assert!(!window.reports_length);
        assert!(!window.is_exhausted);

        let usage = reading(CREDITS, None, account(), now());
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan, None);
        assert_eq!(usage.windows[0].resets_at, None);
        let garbled = reading(
            br#"{"usageUnitsConsumedThisBillingCycle":1,"usageUnitsAvailable":4}"#,
            Some(b"<html>"),
            account(),
            now(),
        );
        assert_eq!(garbled.windows[0].used_fraction, 0.25);
        assert_eq!(garbled.plan, None);
    }

    // AugmentTests.noAllowance, AugmentTests.exhausted, AugmentTests.unreadable
    #[test]
    fn allowance() {
        for json in [
            r#"{"usageUnitsRemaining":15,"usageUnitsConsumedThisBillingCycle":10}"#,
            r#"{"usageUnitsRemaining":15,"usageUnitsConsumedThisBillingCycle":10,"usageUnitsAvailable":0}"#,
            r#"{"usageUnitsRemaining":15,"usageUnitsConsumedThisBillingCycle":-10,"usageUnitsAvailable":100}"#,
            r#"{"usageUnitsRemaining":15,"usageUnitsAvailable":100}"#,
        ] {
            let usage = reading(json.as_bytes(), None, account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::NoLimitsReported
                }
            );
        }
        let usage = reading(
            br#"{"usageUnitsConsumedThisBillingCycle":120,"usageUnitsAvailable":100}"#,
            None,
            account(),
            now(),
        );
        assert!(usage.windows[0].is_exhausted);
        assert_eq!(usage.windows[0].used_fraction, 1.2);
        for body in ["not json", "<html><body>Sign in</body></html>", "[]"] {
            let usage = reading(body.as_bytes(), None, account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }
}

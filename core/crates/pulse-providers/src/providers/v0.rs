use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use serde::Deserialize;

pub struct V0;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::V0,
    display_name: "v0",
    billing: Billing::Subscription,
    icon_resource: "v0",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "v0",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const BILLING_ENDPOINT: &str = "https://api.v0.dev/v1/user/billing";
const RATE_LIMIT_ENDPOINT: &str = "https://api.v0.dev/v1/rate-limits";

fn date_from_epoch(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let whole = seconds.floor();
    let mut secs = whole as i64;
    let mut nanos = ((seconds - whole) * 1_000_000_000.0).round() as i64;
    if nanos >= 1_000_000_000 {
        secs = secs.checked_add(1)?;
        nanos -= 1_000_000_000;
    }
    if nanos < 0 {
        secs = secs.checked_sub(1)?;
        nanos += 1_000_000_000;
    }
    Instant::from_timestamp(secs, nanos as u32)
}

fn date(stamp: Option<f64>) -> Option<Instant> {
    let stamp = stamp.filter(|value| value.is_finite() && *value > 0.0)?;
    let seconds = if stamp >= 1_000_000_000_000.0 {
        stamp / 1000.0
    } else {
        stamp
    };
    date_from_epoch(seconds)
}

#[derive(Deserialize)]
struct BillingKind {
    #[serde(rename = "billingType")]
    billing_type: Option<String>,
}

#[derive(Deserialize)]
struct Envelope<T> {
    data: Option<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TokenBilling {
    balance: Option<TokenBalance>,
    billing_cycle: Option<Cycle>,
}

#[derive(Deserialize)]
struct TokenBalance {
    total: Option<f64>,
    remaining: Option<f64>,
}

#[derive(Deserialize)]
struct Cycle {
    end: Option<f64>,
}

#[derive(Deserialize)]
struct Quota {
    limit: Option<f64>,
    remaining: Option<f64>,
    reset: Option<f64>,
}

fn window(
    id: &str,
    kind: Kind,
    limit: Option<f64>,
    remaining: Option<f64>,
    reset: Option<f64>,
    seconds: i64,
) -> Option<UsageWindow> {
    let limit = limit.filter(|value| value.is_finite() && *value > 0.0)?;
    let remaining = remaining.filter(|value| value.is_finite())?;
    let fraction = (limit - remaining).max(0.0) / limit;
    let mut window = UsageWindow::new(id, kind, fraction, seconds, date(reset));
    window.reports_length = false;
    window.is_exhausted = remaining <= 0.0;
    Some(window)
}

fn reading(
    billing: &[u8],
    rate_limit: Option<&[u8]>,
    account: AccountKey,
    now: Instant,
) -> ProviderUsage {
    let Ok(kind) = serde_json::from_slice::<BillingKind>(billing) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let (total, remaining, reset) = match kind.billing_type.as_deref() {
        Some("token") => {
            let Some(token) = serde_json::from_slice::<Envelope<TokenBilling>>(billing)
                .ok()
                .and_then(|envelope| envelope.data)
            else {
                return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
            };
            let (total, remaining) = match token.balance {
                Some(balance) => (balance.total, balance.remaining),
                None => (None, None),
            };
            (
                total,
                remaining,
                token.billing_cycle.and_then(|cycle| cycle.end),
            )
        }
        Some("legacy") => {
            let Some(legacy) = serde_json::from_slice::<Envelope<Quota>>(billing)
                .ok()
                .and_then(|envelope| envelope.data)
            else {
                return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
            };
            (legacy.limit, legacy.remaining, legacy.reset)
        }
        _ => return ProviderUsage::unavailable(account, Unavailability::UnreadableReply),
    };

    let mut windows = Vec::new();
    if let Some(window) = window(
        "v0.billing",
        Kind::Credits,
        total,
        remaining,
        reset,
        30 * 86_400,
    ) {
        windows.push(window);
    }
    if let Some(data) = rate_limit {
        if let Ok(quota) = serde_json::from_slice::<Quota>(data) {
            if let Some(window) = window(
                "v0.rate_limit",
                Kind::Messages,
                quota.limit,
                quota.remaining,
                quota.reset,
                86_400,
            ) {
                windows.push(window);
            }
        }
    }
    if windows.is_empty() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    windows.sort_by_key(|window| window.window_seconds);
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage
}

#[async_trait]
impl UsageProvider for V0 {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let billing = match ctx
            .env
            .http
            .send(profile_http::bearer(BILLING_ENDPOINT, key))
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused))
        {
            Ok(body) => body,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        // The rate limit is best-effort: the billing allowance is the reading.
        let rate_limit = ctx
            .env
            .http
            .send(profile_http::bearer(RATE_LIMIT_ENDPOINT, key))
            .await
            .ok()
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused).ok());
        reading(
            &billing,
            rate_limit.as_deref(),
            ctx.account,
            ctx.env.clock.now(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // V0Tests.zeroReset
    #[test]
    fn zero_reset() {
        assert_eq!(date(Some(0.0)), None);
        assert_eq!(date(Some(-5.0)), None);
    }

    // V0Tests.legacy
    #[test]
    fn millisecond_reset() {
        let parsed = date(Some(1_800_000_000_000.0)).expect("date");
        assert_eq!(
            parsed.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "2027-01-15T08:00:00.000Z"
        );
    }
}

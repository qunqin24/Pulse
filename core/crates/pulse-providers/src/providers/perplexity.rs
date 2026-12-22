use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::DateTime;
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde_json::{Map, Value};
use std::time::Duration;

pub struct Perplexity;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Perplexity,
    display_name: "Perplexity",
    billing: Billing::Api,
    icon_resource: "perplexity",
    credential: Credential::SessionCookie {
        host: "www.perplexity.ai",
        cookies: &["__Secure-next-auth.session-token"],
    },
    brand_colour: Some(0x20808D),
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "perplexity",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://www.perplexity.ai/rest/billing/credits?version=2.18&source=default";
const COOKIE_NAME: &str = "__Secure-next-auth.session-token";
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

fn keep_cookie(header: &str) -> Option<String> {
    let mut kept = None;
    for part in header.split(';') {
        let trimmed = part.trim_matches([' ', '\t']);
        let Some((name, value)) = trimmed.split_once('=') else {
            continue;
        };
        if name == COOKIE_NAME && !value.is_empty() {
            kept = Some(format!("{COOKIE_NAME}={value}"));
            break;
        }
    }
    kept
}

fn instant_from_seconds(seconds: f64) -> Option<Instant> {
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
    if !(0..1_000_000_000).contains(&nanos) {
        return None;
    }
    DateTime::from_timestamp(secs, nanos as u32)
}

fn field<'a>(object: &'a Map<String, Value>, snake: &str, camel: &str) -> Option<&'a Value> {
    object.get(snake).or_else(|| object.get(camel))
}

fn number(object: &Map<String, Value>, snake: &str, camel: &str) -> Option<f64> {
    match field(object, snake, camel)? {
        Value::Number(value) => value.as_f64().filter(|n| n.is_finite()),
        _ => None,
    }
}

fn reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(root) = serde_json::from_slice::<Value>(data) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(root) = root.as_object() else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(grants) = field(root, "credit_grants", "creditGrants") else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(grants) = grants.as_array() else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let mut grants_objects = Vec::with_capacity(grants.len());
    for grant in grants {
        let Some(object) = grant.as_object() else {
            return unavailable(account, Unavailability::UnreadableReply);
        };
        grants_objects.push(object);
    }

    let live: Vec<&Map<String, Value>> = grants_objects
        .into_iter()
        .filter(
            |grant| match number(grant, "expires_at_ts", "expiresAtTs") {
                Some(expiry) => instant_from_seconds(expiry).is_some_and(|at| at > now),
                None => true,
            },
        )
        .collect();
    let total = |kind: &str| -> f64 {
        live.iter()
            .filter(|grant| grant.get("type").and_then(Value::as_str) == Some(kind))
            .filter_map(|grant| number(grant, "amount_cents", "amountCents"))
            .sum()
    };
    let recurring = total("recurring");
    let others: f64 = live
        .iter()
        .filter(|grant| grant.get("type").and_then(Value::as_str) != Some("recurring"))
        .filter_map(|grant| number(grant, "amount_cents", "amountCents"))
        .sum();
    let purchased = number(
        root,
        "current_period_purchased_cents",
        "currentPeriodPurchasedCents",
    )
    .unwrap_or(0.0);
    let used = number(root, "total_usage_cents", "totalUsageCents");

    let mut windows = Vec::new();
    if recurring > 0.0 && others <= 0.0 && purchased <= 0.0 {
        if let Some(used) = used.filter(|used| *used >= 0.0) {
            let renewal = number(root, "renewal_date_ts", "renewalDateTs")
                .filter(|stamp| *stamp > 0.0)
                .and_then(instant_from_seconds);
            let mut window = UsageWindow::new(
                "perplexity.recurring",
                Kind::Credits,
                used / recurring,
                30 * 86_400,
                renewal,
            );
            window.reports_length = false;
            window.is_exhausted = used >= recurring;
            windows.push(window);
        }
    }

    let balance = number(root, "balance_cents", "balanceCents")
        .filter(|cents| *cents >= 0.0)
        .map(|cents| cents / 100.0);
    if windows.is_empty() && balance.is_none() {
        return unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    if let Some(amount) = balance {
        usage.has_balance = true;
        usage.credit_remaining = Some(CreditAmount {
            amount,
            currency: "USD".into(),
        });
    }
    usage
}

#[async_trait]
impl UsageProvider for Perplexity {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx.trimmed_credential().and_then(keep_cookie) else {
            return unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let mut request = Request::get(ENDPOINT);
        request.headers.insert("Cookie".into(), cookie);
        request
            .headers
            .insert("Accept".into(), "application/json".into());
        request
            .headers
            .insert("Origin".into(), "https://www.perplexity.ai".into());
        request.headers.insert(
            "Referer".into(),
            "https://www.perplexity.ai/account/usage".into(),
        );
        request
            .headers
            .insert("User-Agent".into(), USER_AGENT.into());
        request.timeout = Duration::from_secs(15);
        let reply = match ctx.env.http.send(request).await {
            Ok(reply) => reply,
            Err(_) => return unavailable(ctx.account, Unavailability::Unreachable),
        };
        if (300..400).contains(&reply.status) {
            return unavailable(ctx.account, Unavailability::SessionExpired);
        }
        match profile_http::classify(reply, Unavailability::SessionExpired) {
            Err(reason) => unavailable(ctx.account, reason),
            Ok(data) => reading(&data, ctx.account, ctx.env.clock.now()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;
    use pulse_model::ProviderId;

    fn now() -> Instant {
        DateTime::from_timestamp(1_788_000_000, 0).unwrap_or_default()
    }
    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::Perplexity)
    }

    // PerplexityTests.recurringOnly
    #[test]
    fn recurring_only() {
        let data =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/perplexity-credits.json");
        let usage = reading(data, account(), now());
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.windows.len(), 1);
        let window = &usage.windows[0];
        assert_eq!(window.kind, Kind::Credits);
        assert_eq!(window.used_fraction, 180.0 / 500.0);
        assert!(!window.reports_length);
        assert_eq!(window.resets_at, DateTime::from_timestamp(1_790_812_800, 0));
        let balance = usage.credit_remaining.as_ref();
        assert_eq!(balance.map(|b| b.amount), Some(3.2));
        assert_eq!(balance.map(|b| b.currency.as_str()), Some("USD"));
    }

    // PerplexityTests.noRecurring
    #[test]
    fn no_recurring() {
        let reply = br#"{"balance_cents":0,"renewal_date_ts":1790812800,"current_period_purchased_cents":0,"credit_grants":[],"total_usage_cents":0}"#;
        let usage = reading(reply, account(), now());
        assert!(usage.windows.is_empty());
        assert_eq!(usage.credit_remaining.as_ref().map(|b| b.amount), Some(0.0));
    }

    // PerplexityTests.unreadable
    #[test]
    fn unreadable() {
        for text in ["not json", "{}", r#"{"balance_cents":5}"#] {
            let usage = reading(text.as_bytes(), account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // PerplexityTests.missingSession
    #[test]
    fn cookie_filter() {
        assert_eq!(keep_cookie("next-auth.csrf-token=abc"), None);
        assert_eq!(keep_cookie(""), None);
        assert_eq!(
            keep_cookie("__cf_bm=x; __Secure-next-auth.session-token=t; theme=d"),
            Some("__Secure-next-auth.session-token=t".into())
        );
    }
}

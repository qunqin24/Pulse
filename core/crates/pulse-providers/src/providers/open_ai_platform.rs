use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, CreditAmount, Instant, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource,
};
use serde::Deserialize;

pub struct OpenAIPlatform;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::OpenAIPlatform,
    display_name: "OpenAI API",
    billing: Billing::Api,
    icon_resource: "openai",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "openai-api",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const CREDIT_GRANTS: &str = "https://api.openai.com/v1/dashboard/billing/credit_grants";
const CURRENCY: &str = "USD";

#[derive(Deserialize)]
struct Reply {
    #[serde(rename = "total_granted")]
    total_granted: Option<f64>,
    #[serde(rename = "total_used")]
    total_used: Option<f64>,
    #[serde(rename = "total_available")]
    total_available: Option<f64>,
}

/// One day of the organization's costs, asked only to learn whether the key is
/// an Admin key. The figures are not read.
fn costs_probe(now: Instant) -> String {
    let start = now.timestamp() - 86_400;
    format!("https://api.openai.com/v1/organization/costs?start_time={start}&limit=1")
}

fn reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(data) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    if reply.total_granted.is_none()
        && reply.total_used.is_none()
        && reply.total_available.is_none()
    {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    }
    let Some(available) = reply
        .total_available
        .filter(|value| value.is_finite() && *value >= 0.)
    else {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    };
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.has_balance = true;
    usage.credit_remaining = Some(CreditAmount {
        amount: available,
        currency: CURRENCY.into(),
    });
    usage
}

#[async_trait]
impl UsageProvider for OpenAIPlatform {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let reply = match ctx
            .env
            .http
            .send(profile_http::bearer(CREDIT_GRANTS, key))
            .await
        {
            Ok(reply) => reply,
            Err(_) => {
                return ProviderUsage::unavailable(ctx.account, Unavailability::Unreachable);
            }
        };
        match reply.status {
            200..=299 | 429 | 500.. => {
                match profile_http::classify(reply, Unavailability::ApiKeyRefused) {
                    Ok(data) => reading(&data, ctx.account, ctx.env.clock.now()),
                    Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
                }
            }
            _ => {
                // Refused, or a route this key's kind cannot see: ask the
                // Admin API whether the key itself is any good.
                let probe = profile_http::bearer(costs_probe(ctx.env.clock.now()), key);
                match ctx.env.http.send(probe).await {
                    Ok(reply) => match profile_http::classify(reply, Unavailability::ApiKeyRefused)
                    {
                        Ok(_) => ProviderUsage::unavailable(
                            ctx.account,
                            Unavailability::NoLimitsReported,
                        ),
                        Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
                    },
                    Err(_) => ProviderUsage::unavailable(ctx.account, Unavailability::Unreachable),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRANTS: &str = r#"{"object":"credit_summary","total_granted":18.0,"total_used":5.7,"total_available":12.3,"grants":{"object":"list","data":[{"object":"credit_grant","id":"grant-1","grant_amount":18.0,"used_amount":5.7,"effective_at":1767225600,"expires_at":1798761600}]}}"#;

    fn now() -> Instant {
        "2026-05-20T08:00:00Z".parse().unwrap()
    }

    fn read(json: &str) -> ProviderUsage {
        reading(
            json.as_bytes(),
            AccountKey::primary(ProviderId::OpenAIPlatform),
            now(),
        )
    }

    // OpenAIPlatformTests.balance
    #[test]
    fn balance() {
        let usage = read(GRANTS);
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == AccountKey::primary(ProviderId::OpenAIPlatform));
        assert!(usage.windows.is_empty());
        let credit = usage.credit_remaining.unwrap();
        assert_eq!(credit.amount, 12.3);
        assert_eq!(credit.currency, "USD");
        assert!(usage.has_balance);
    }

    // OpenAIPlatformTests.unreadable
    #[test]
    fn unreadable() {
        for json in ["not json", "{}", "[]"] {
            assert_eq!(
                read(json).state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // OpenAIPlatformTests.noBalance
    #[test]
    fn no_balance() {
        for json in [
            r#"{"total_granted":5,"total_used":7,"total_available":-2}"#,
            r#"{"total_granted":5,"total_used":1}"#,
        ] {
            let usage = read(json);
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::NoLimitsReported
                }
            );
            assert!(!usage.has_balance);
            assert!(usage.credit_remaining.is_none());
        }
    }

    #[test]
    fn probe_asks_for_one_day_of_costs() {
        assert_eq!(
            costs_probe(now()),
            "https://api.openai.com/v1/organization/costs?start_time=1779177600&limit=1"
        );
    }
}

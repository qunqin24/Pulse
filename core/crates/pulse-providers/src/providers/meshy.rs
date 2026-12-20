use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{ProviderId, ProviderUsage, State, Unavailability, UnitBalance, UsageSource};
use serde::Deserialize;

pub struct Meshy;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Meshy,
    display_name: "Meshy",
    billing: Billing::Api,
    icon_resource: "meshy",
    credential: Credential::ApiKey { optional: false },
    brand_colour: Some(0xC5F955),
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "meshy",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: true,
};

#[derive(Deserialize)]
struct Reply {
    balance: Option<f64>,
}

fn decode(body: &[u8]) -> Result<f64, Unavailability> {
    let reply: Reply = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    match reply.balance {
        Some(balance) if balance.is_finite() && balance >= 0. => Ok(balance),
        _ => Err(Unavailability::UnreadableReply),
    }
}

#[async_trait]
impl UsageProvider for Meshy {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let request = profile_http::bearer("https://api.meshy.ai/openapi/v2/balance", key);
        let body = match ctx
            .env
            .http
            .send(request)
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused))
        {
            Ok(body) => body,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        match decode(&body) {
            Ok(balance) => {
                let now = ctx.env.clock.now();
                let mut usage = ProviderUsage::new(ctx.account, State::Live, Some(now));
                usage.has_balance = true;
                usage.unit_balance = Some(UnitBalance {
                    amount: balance,
                    unit: "credits".into(),
                    reserved: None,
                });
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // MeshyTests.balance, MeshyTests.cappedMember, MeshyTests.zero
    #[test]
    fn reading() {
        assert_eq!(
            decode(
                br#"{"balance":9800,"monthly_credits":600,"permanent_credits":9200,"monthly_resets_at":1793491200000}"#
            )
            .unwrap(),
            9800.
        );
        assert_eq!(
            decode(
                br#"{"balance":50,"monthly_credits":600,"permanent_credits":400,"monthly_resets_at":null}"#
            )
            .unwrap(),
            50.
        );
        assert_eq!(
            decode(
                br#"{"balance":0,"monthly_credits":0,"permanent_credits":0,"monthly_resets_at":null}"#
            )
            .unwrap(),
            0.
        );
    }

    // MeshyTests.unreadable
    #[test]
    fn unreadable() {
        for json in [
            "not json",
            "{}",
            r#"{"monthly_credits":600}"#,
            r#"{"balance":"100"}"#,
            r#"{"balance":-1}"#,
        ] {
            assert_eq!(
                decode(json.as_bytes()).unwrap_err(),
                Unavailability::UnreadableReply
            );
        }
    }
}

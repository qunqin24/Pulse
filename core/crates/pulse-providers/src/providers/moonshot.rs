use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{CreditAmount, ProviderId, ProviderUsage, State, Unavailability, UsageSource};
use serde::Deserialize;

pub struct Moonshot;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Moonshot,
    display_name: "Moonshot",
    billing: Billing::Api,
    icon_resource: "moonshot",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "moonshot",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[derive(Deserialize)]
struct Reply {
    code: i64,
    status: bool,
    data: Option<Balance>,
}
#[derive(Deserialize)]
struct Balance {
    available_balance: Option<f64>,
}

fn amount(body: &[u8]) -> Result<f64, Unavailability> {
    let reply: Reply = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    if reply.code != 0 || !reply.status {
        return Err(Unavailability::ServerError);
    }
    reply
        .data
        .and_then(|data| data.available_balance)
        .filter(|n| n.is_finite())
        .ok_or(Unavailability::UnreadableReply)
}
#[async_trait]
impl UsageProvider for Moonshot {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let memo = format!("moonshot.region.{}", profile_http::fingerprint(key));
        let china_first = ctx.env.memo.get(&memo).as_deref() == Some("china");
        for china in [china_first, !china_first] {
            let (host, region, currency) = if china {
                ("api.moonshot.cn", "china", "CNY")
            } else {
                ("api.moonshot.ai", "international", "USD")
            };
            let request = profile_http::bearer(format!("https://{host}/v1/users/me/balance"), key);
            let result = ctx
                .env
                .http
                .send(request)
                .await
                .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused));
            let body = match result {
                Err(Unavailability::ApiKeyRefused) => continue,
                Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
                Ok(body) => body,
            };
            // Swift remembers the accepting host even if the balance is malformed.
            ctx.env.memo.set(&memo, Some(region.into()));
            let amount = match amount(&body) {
                Ok(n) => n,
                Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
            };
            let mut usage = ProviderUsage::new(ctx.account, State::Live, Some(ctx.env.clock.now()));
            usage.credit_remaining = Some(CreditAmount {
                amount,
                currency: currency.into(),
            });
            usage.has_balance = true;
            return usage;
        }
        ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyRefused)
    }
}

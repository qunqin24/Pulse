use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{ProviderId, ProviderUsage, State, Unavailability, UnitBalance, UsageSource};
use serde::Deserialize;

pub struct Tripo;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Tripo,
    display_name: "Tripo",
    billing: Billing::Api,
    icon_resource: "tripo",
    credential: Credential::ApiKey { optional: false },
    brand_colour: Some(0xF8CF00),
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "tripo",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: true,
};
const ENDPOINT: &str = "https://openapi.tripo3d.ai/v3/account/balance";

#[derive(Deserialize)]
struct Reply {
    code: Option<i64>,
    data: Option<Balance>,
}
#[derive(Deserialize)]
struct Balance {
    balance: Option<f64>,
    frozen: Option<f64>,
}

fn balance(body: &[u8]) -> Result<(f64, Option<f64>), Unavailability> {
    let reply: Reply = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    let code = reply.code.ok_or(Unavailability::UnreadableReply)?;
    if code != 0 {
        return Err(Unavailability::ServerError);
    }
    let data = reply.data.ok_or(Unavailability::UnreadableReply)?;
    let amount = data
        .balance
        .filter(|b| b.is_finite() && *b >= 0.)
        .ok_or(Unavailability::UnreadableReply)?;
    let reserved = data.frozen.filter(|f| f.is_finite() && *f > 0.);
    Ok((amount, reserved))
}

#[async_trait]
impl UsageProvider for Tripo {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let request = profile_http::bearer(ENDPOINT, key);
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
        match balance(&body) {
            Ok((amount, reserved)) => {
                let mut usage =
                    ProviderUsage::new(ctx.account, State::Live, Some(ctx.env.clock.now()));
                usage.has_balance = true;
                usage.unit_balance = Some(UnitBalance {
                    amount,
                    unit: "credits".into(),
                    reserved,
                });
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

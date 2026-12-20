use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{CreditAmount, ProviderId, ProviderUsage, State, Unavailability, UsageSource};
use serde::Deserialize;

pub struct VercelAIGateway;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::VercelAIGateway,
    display_name: "Vercel AI Gateway",
    billing: Billing::Api,
    icon_resource: "vercel",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "vercel-ai-gateway",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};
const ENDPOINT: &str = "https://ai-gateway.vercel.sh/v1/credits";

#[derive(Deserialize)]
struct Reply {
    balance: Option<String>,
}

fn whitespace(c: char) -> bool {
    c == '\t'
        || matches!(
            c as u32,
            0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
        )
}

fn amount(body: &[u8]) -> Result<f64, Unavailability> {
    let reply: Reply = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    let text = reply
        .balance
        .as_deref()
        .map(|s| s.trim_matches(whitespace))
        .ok_or(Unavailability::UnreadableReply)?;
    text.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or(Unavailability::UnreadableReply)
}

#[async_trait]
impl UsageProvider for VercelAIGateway {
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
        match amount(&body) {
            Ok(amount) => {
                let mut usage =
                    ProviderUsage::new(ctx.account, State::Live, Some(ctx.env.clock.now()));
                usage.credit_remaining = Some(CreditAmount {
                    amount,
                    currency: "USD".into(),
                });
                usage.has_balance = true;
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

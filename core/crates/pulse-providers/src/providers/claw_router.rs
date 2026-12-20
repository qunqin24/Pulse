use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use serde::Deserialize;

pub struct ClawRouter;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::ClawRouter,
    display_name: "ClawRouter",
    billing: Billing::Api,
    icon_resource: "openclaw",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "clawrouter",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};
const ENDPOINT: &str = "https://clawrouter.openclaw.ai/v1/usage";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reply {
    budget: Option<Budget>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Budget {
    configured: Option<bool>,
    limit_micros: Option<i64>,
    spent_micros: Option<i64>,
}

fn windows(body: &[u8]) -> Result<Vec<UsageWindow>, Unavailability> {
    let reply: Reply = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    let budget = reply.budget.ok_or(Unavailability::UnreadableReply)?;
    let configured = budget.configured.ok_or(Unavailability::UnreadableReply)?;
    let limit = budget
        .limit_micros
        .ok_or(Unavailability::NoLimitsReported)?;
    let spent = budget
        .spent_micros
        .ok_or(Unavailability::NoLimitsReported)?;
    if !configured || limit <= 0 || spent < 0 {
        return Err(Unavailability::NoLimitsReported);
    }
    let fraction = spent as f64 / limit as f64;
    let mut window = UsageWindow::new(
        "clawrouter.monthly",
        Kind::Monthly,
        fraction,
        30 * 86400,
        None,
    );
    window.reports_length = false;
    window.is_exhausted = fraction >= 1.;
    Ok(vec![window])
}

#[async_trait]
impl UsageProvider for ClawRouter {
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
        match windows(&body) {
            Ok(windows) => {
                let mut usage =
                    ProviderUsage::new(ctx.account, State::Live, Some(ctx.env.clock.now()));
                usage.windows = windows;
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

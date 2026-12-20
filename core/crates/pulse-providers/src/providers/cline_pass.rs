use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use serde::Deserialize;

pub struct ClinePass;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::ClinePass,
    display_name: "ClinePass",
    billing: Billing::Subscription,
    icon_resource: "cline",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "clinepass",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};
const ENDPOINT: &str = "https://api.cline.bot/api/v1/users/me/plan/usage-limits";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reply {
    success: Option<bool>,
    data: Option<Payload>,
}
#[derive(Deserialize)]
struct Payload {
    limits: Option<Vec<Limit>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limit {
    #[serde(rename = "type")]
    kind: Option<String>,
    percent_used: Option<f64>,
    resets_at: Option<String>,
}

fn date(text: Option<&str>) -> Option<chrono::DateTime<chrono::Utc>> {
    let text = text.filter(|s| !s.is_empty())?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|d| d.to_utc())
}

fn windows(body: &[u8]) -> Result<Vec<UsageWindow>, Unavailability> {
    let reply: Reply = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    if reply.success != Some(true) {
        return Err(Unavailability::UnreadableReply);
    }
    let limits = reply
        .data
        .and_then(|data| data.limits)
        .ok_or(Unavailability::UnreadableReply)?;
    let mut windows: Vec<_> = limits
        .into_iter()
        .filter_map(|limit| {
            let (kind, seconds, reports_length) = match limit.kind.as_deref()? {
                "five_hour" => (Kind::FiveHour, 5 * 3600, true),
                "weekly" => (Kind::Weekly, 7 * 86400, true),
                "monthly" => (Kind::Monthly, 30 * 86400, false),
                _ => return None,
            };
            let percent = limit.percent_used.filter(|p| p.is_finite() && *p >= 0.)?;
            let id = format!("clinepass.{}", limit.kind.as_deref()?);
            let mut window = UsageWindow::new(
                id,
                kind,
                percent / 100.,
                seconds,
                date(limit.resets_at.as_deref()),
            );
            window.reports_length = reports_length;
            window.is_exhausted = percent >= 100.;
            Some(window)
        })
        .collect();
    windows.sort_by_key(|w| w.window_seconds);
    if windows.is_empty() {
        return Err(Unavailability::NoLimitsReported);
    }
    Ok(windows)
}

#[async_trait]
impl UsageProvider for ClinePass {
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

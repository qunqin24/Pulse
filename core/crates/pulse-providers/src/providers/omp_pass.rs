use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use serde::Deserialize;

pub struct OmpPass;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::OmpPass,
    display_name: "omp pass",
    billing: Billing::Subscription,
    icon_resource: "omp",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "omp-pass",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};
const ENDPOINT: &str = "https://cloud.stencil.so/v1/usage";

#[derive(Deserialize)]
struct Reply {
    plan: Option<Plan>,
    windows: Option<Windows>,
}
#[derive(Deserialize)]
struct Plan {
    name: Option<String>,
    status: Option<String>,
    /// True only where the service says so; another shape is not a reason to
    /// refuse the whole reply.
    exempt: Option<serde_json::Value>,
}
#[derive(Deserialize)]
struct Windows {
    rolling5h: Option<Window>,
    weekly7d: Option<Window>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Window {
    used_fraction: Option<f64>,
    resets_at: Option<f64>,
    state: Option<String>,
}

fn date(stamp: Option<f64>) -> Option<Instant> {
    let stamp = stamp.filter(|stamp| *stamp > 0.)?;
    let millis = if stamp < 1e12 { stamp * 1000. } else { stamp };
    chrono::DateTime::from_timestamp_millis(millis as i64)
}

fn window(id: &str, kind: Kind, seconds: i64, from: Option<Window>) -> Option<UsageWindow> {
    let from = from?;
    let used = from.used_fraction.filter(|f| f.is_finite() && *f >= 0.)?;
    let mut window = UsageWindow::new(id, kind, used, seconds, date(from.resets_at));
    window.is_exhausted = from.state.as_deref() == Some("exhausted") || used >= 1.;
    Some(window)
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let reply = match serde_json::from_slice::<Reply>(body) {
        Ok(reply) if reply.plan.is_some() || reply.windows.is_some() => reply,
        _ => return ProviderUsage::unavailable(account, Unavailability::UnreadableReply),
    };
    let status = reply.plan.as_ref().and_then(|plan| plan.status.as_deref());
    if matches!(status, Some("none" | "canceled")) {
        return ProviderUsage::unavailable(account, Unavailability::NoPlan);
    }
    let (five, week) = reply
        .windows
        .map_or((None, None), |w| (w.rolling5h, w.weekly7d));
    let windows: Vec<_> = [
        window("omppass.five_hour", Kind::FiveHour, 5 * 3600, five),
        window("omppass.weekly", Kind::Weekly, 7 * 86400, week),
    ]
    .into_iter()
    .flatten()
    .collect();
    if windows.is_empty() {
        // An unmetered account has no limits, and those it had before are over:
        // only `NoPlan` takes the kept ones away.
        let exempt = reply.plan.as_ref().and_then(|plan| plan.exempt.as_ref());
        let reason = if exempt == Some(&serde_json::Value::Bool(true)) {
            Unavailability::NoPlan
        } else {
            Unavailability::NoLimitsReported
        };
        return ProviderUsage::unavailable(account, reason);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = reply
        .plan
        .and_then(|plan| plan.name)
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    usage
}

#[async_trait]
impl UsageProvider for OmpPass {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        match ctx
            .env
            .http
            .send(profile_http::bearer(ENDPOINT, key))
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused))
        {
            Ok(body) => reading(&body, ctx.account, ctx.env.clock.now()),
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

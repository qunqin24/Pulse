use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;

pub struct ElevenLabs;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::ElevenLabs,
    display_name: "ElevenLabs",
    billing: Billing::Subscription,
    icon_resource: "elevenlabs",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "elevenlabs",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://api.elevenlabs.io/v1/user/subscription";

fn request(key: &str) -> Request {
    let mut request = Request::get(ENDPOINT);
    request.headers.insert("xi-api-key".into(), key.to_owned());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request
}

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

#[derive(Deserialize)]
struct Reply {
    tier: Option<String>,
    #[serde(rename = "character_count")]
    character_count: Option<f64>,
    #[serde(rename = "character_limit")]
    character_limit: Option<f64>,
    #[serde(rename = "next_character_count_reset_unix")]
    next_character_count_reset_unix: Option<f64>,
}

fn plan(tier: Option<&str>) -> Option<String> {
    let tier = tier?.trim();
    if tier.is_empty() {
        return None;
    }
    let spaced = tier.replace('_', " ");
    let mut out = String::with_capacity(spaced.len());
    let mut start = true;
    for c in spaced.chars() {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        start = !c.is_alphanumeric();
    }
    Some(out)
}

fn reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(data) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let mut windows = Vec::new();
    if let (Some(used), Some(limit)) = (reply.character_count, reply.character_limit) {
        if used.is_finite() && used >= 0.0 && limit.is_finite() && limit > 0.0 {
            let reset = reply
                .next_character_count_reset_unix
                .filter(|stamp| *stamp > 0.0)
                .and_then(date_from_epoch);
            let mut window = UsageWindow::new(
                "elevenlabs.characters",
                Kind::Credits,
                used / limit,
                30 * 86_400,
                reset,
            );
            window.reports_length = false;
            window.is_exhausted = used >= limit;
            windows.push(window);
        }
    }
    if windows.is_empty() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan(reply.tier.as_deref());
    usage
}

#[async_trait]
impl UsageProvider for ElevenLabs {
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
            .send(request(key))
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused))
        {
            Ok(body) => reading(&body, ctx.account, ctx.env.clock.now()),
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ElevenLabsTests.header
    #[test]
    fn header() {
        let request = request("abc");
        assert_eq!(request.header("xi-api-key"), Some("abc"));
        assert_eq!(request.header("Authorization"), None);
        assert!(request.url.starts_with("https://api.elevenlabs.io/"));
    }

    // ElevenLabsTests.plan
    #[test]
    fn plan_names() {
        assert_eq!(
            plan(Some("growing_business")).as_deref(),
            Some("Growing Business")
        );
        assert_eq!(plan(Some("creator")).as_deref(), Some("Creator"));
        assert_eq!(plan(Some("  ")), None);
    }
}

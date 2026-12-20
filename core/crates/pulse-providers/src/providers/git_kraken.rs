use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use serde::Deserialize;

pub struct GitKraken;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::GitKraken,
    display_name: "GitKraken AI",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "gitkraken",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://api.gitkraken.dev/v1/ai-tasks/usage";

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

fn profile_date(text: &str) -> Option<Instant> {
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

/// The token alone, without a leading "Bearer", or nil if nothing is left.
fn token(pasted: Option<&str>) -> Option<&str> {
    let pasted = pasted?;
    let mut words = pasted.split_whitespace();
    let first = words.next()?;
    let mut rest = vec![];
    if !first.eq_ignore_ascii_case("bearer") {
        rest.push(first);
    }
    rest.extend(words);
    if rest.len() != 1 {
        return None;
    }
    rest.first().copied()
}

fn fraction(used: Option<f64>, limit: Option<f64>) -> Option<f64> {
    let used = used?;
    let limit = limit?;
    if !used.is_finite() || used < 0.0 || !limit.is_finite() || limit <= 0.0 {
        return None;
    }
    Some(used / limit)
}

fn window(id: &str, kind: Kind, used: f64, resets_at: Option<Instant>) -> UsageWindow {
    let mut window = UsageWindow::new(id, kind, used, 7 * 86_400, resets_at);
    window.reports_length = false;
    window.is_exhausted = used >= 1.0;
    window
}

#[derive(Deserialize)]
struct Quota {
    used: Option<f64>,
    limit: Option<f64>,
}

#[derive(Deserialize)]
struct Payload {
    used: Option<f64>,
    limit: Option<f64>,
    #[serde(rename = "resetsOn")]
    resets_on: Option<String>,
    organization: Option<Quota>,
}

#[derive(Deserialize)]
struct Reply {
    data: Option<Payload>,
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(body) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(payload) = reply.data else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(used) = payload.used else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let resets_at = payload.resets_on.as_deref().and_then(profile_date);
    let mut windows = vec![];
    if let Some(personal) = fraction(Some(used), payload.limit) {
        windows.push(window(
            "gitkraken.personal",
            Kind::Credits,
            personal,
            resets_at,
        ));
    }
    let organization = payload.organization.as_ref();
    if let Some(shared) = fraction(
        organization.and_then(|quota| quota.used),
        organization.and_then(|quota| quota.limit),
    ) {
        windows.push(window(
            "gitkraken.organization",
            Kind::SharedCredits,
            shared,
            resets_at,
        ));
    }
    if windows.is_empty() {
        return unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage
}

#[async_trait]
impl UsageProvider for GitKraken {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(token) = token(ctx.trimmed_credential()) else {
            return unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let mut request = profile_http::bearer(ENDPOINT, token);
        request.headers.insert("Client-Name".into(), "Pulse".into());
        request
            .headers
            .insert("Client-Version".into(), ctx.env.app_version.clone());
        let result = ctx
            .env
            .http
            .send(request)
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused));
        match result {
            Ok(body) => reading(&body, ctx.account, ctx.env.clock.now()),
            Err(reason) => unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixed_now() -> Instant {
        DateTime::from_timestamp(1_779_264_000, 0).unwrap_or_default()
    }

    fn reading_value(value: serde_json::Value) -> ProviderUsage {
        reading(
            value.to_string().as_bytes(),
            AccountKey::primary(ProviderId::GitKraken),
            fixed_now(),
        )
    }

    // GitKrakenTests.credits
    #[test]
    fn credits() {
        let usage = reading_value(json!({
            "data": {
                "used": 120, "limit": 400, "resetsOn": "2026-07-06T00:00:00+02:00",
                "organization": {"used": 900, "limit": 3000}, "sharedUsed": 300
            }
        }));
        assert_eq!(usage.state, State::Live);
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Credits, Kind::SharedCredits]
        );
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.3, 0.3]
        );
        assert_eq!(
            usage.windows[0].resets_at,
            profile_date("2026-07-05T22:00:00Z")
        );
        assert!(usage.windows.iter().all(|w| !w.reports_length));
    }

    // GitKrakenTests.unlimited
    #[test]
    fn unlimited() {
        let usage = reading_value(json!({
            "data": {
                "used": 50, "limit": -1, "resetsOn": "2026-07-06T00:00:00Z",
                "organization": {"used": 1, "limit": 0}
            }
        }));
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // GitKrakenTests.malformedPool
    #[test]
    fn malformed_pool() {
        let usage = reading_value(json!({
            "data": {
                "used": 10, "limit": 100, "resetsOn": "2026-07-06T00:00:00Z",
                "organization": {"used": -4, "limit": 100}
            }
        }));
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Credits]
        );
    }

    // GitKrakenTests.unreadable
    #[test]
    fn unreadable() {
        for text in ["not json", r#"{"error":"nope"}"#, r#"{"data":{}}"#] {
            let usage = reading(
                text.as_bytes(),
                AccountKey::primary(ProviderId::GitKraken),
                fixed_now(),
            );
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // GitKrakenTests.pastedHeader
    #[test]
    fn pasted_header() {
        assert_eq!(token(Some("Bearer abc.def")), Some("abc.def"));
        assert_eq!(token(Some("abc.def")), Some("abc.def"));
        assert_eq!(token(Some("Bearer")), None);
    }

    // GitKrakenTests.missingToken
    #[test]
    fn missing_token() {
        assert_eq!(token(None), None);
        assert_eq!(token(Some("  ")), None);
        assert_eq!(token(Some("Bearer ")), None);
    }
}

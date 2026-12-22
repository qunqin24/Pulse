use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::DateTime;
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Request;
use serde_json::Value;
use std::time::Duration;

pub struct RaycastAI;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::RaycastAI,
    display_name: "Raycast AI",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::SessionCookie {
        host: "www.raycast.com",
        cookies: &["__raycast_session", "csrf_token"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "raycast-ai",
    discovery_paths: &["/Applications/Raycast.app"],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://www.raycast.com/frontend_api/current_user/ai_credits";

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

fn profile_date(text: Option<&str>) -> Option<Instant> {
    let text = text?;
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&chrono::Utc))
}

fn amount(value: Option<&Value>) -> Option<f64> {
    let parsed = match value? {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => text.trim_matches([' ', '\t']).parse::<f64>().ok()?,
        _ => return None,
    };
    parsed.is_finite().then_some(parsed)
}

fn plan(tier: Option<&str>) -> Option<String> {
    let tier = tier?.trim();
    if tier.is_empty() {
        return None;
    }
    Some(match tier {
        "pro" => "Pro".into(),
        "pro_plus" => "Pro+".into(),
        "max" => "Max".into(),
        other => other.into(),
    })
}

fn reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(root) = serde_json::from_slice::<Value>(data) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(root) = root.as_object() else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let next_credits_at = match root.get("next_credits_at") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.as_str()),
        Some(_) => return unavailable(account, Unavailability::UnreadableReply),
    };
    let tier = match root.get("funding_subscription") {
        None | Some(Value::Null) => None,
        Some(Value::Object(funding)) => match funding.get("tier") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => Some(text.as_str()),
            Some(_) => return unavailable(account, Unavailability::UnreadableReply),
        },
        Some(_) => return unavailable(account, Unavailability::UnreadableReply),
    };
    let remaining = amount(root.get("remaining_balance_credits"));
    let total = amount(root.get("total_balance_credits"));

    let mut windows = Vec::new();
    if let (Some(remaining), Some(total)) = (remaining, total) {
        if remaining.is_finite() && remaining >= 0.0 && total.is_finite() && total > 0.0 {
            let mut window = UsageWindow::new(
                "raycast.ai_credits",
                Kind::Credits,
                (total - remaining).max(0.0) / total,
                30 * 86_400,
                profile_date(next_credits_at),
            );
            window.reports_length = false;
            window.is_exhausted = remaining <= 0.0;
            windows.push(window);
        }
    }
    if windows.is_empty() {
        return unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan(tier);
    usage
}

#[async_trait]
impl UsageProvider for RaycastAI {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx.trimmed_credential() else {
            return unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let mut request = Request::get(ENDPOINT);
        request.headers.insert("Cookie".into(), cookie.into());
        request
            .headers
            .insert("Accept".into(), "application/json".into());
        request
            .headers
            .insert("Origin".into(), "https://www.raycast.com".into());
        request
            .headers
            .insert("Referer".into(), "https://www.raycast.com/settings".into());
        request.timeout = Duration::from_secs(15);
        let reply = match ctx.env.http.send(request).await {
            Ok(reply) => reply,
            Err(_) => return unavailable(ctx.account, Unavailability::Unreachable),
        };
        match profile_http::classify(reply, Unavailability::SessionExpired) {
            Err(reason) => unavailable(ctx.account, reason),
            Ok(data) => reading(&data, ctx.account, ctx.env.clock.now()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::ProviderId;

    fn now() -> Instant {
        DateTime::from_timestamp(1_788_000_000, 0).unwrap_or_default()
    }
    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::RaycastAI)
    }

    // RaycastAITests.credits
    #[test]
    fn credits() {
        let data =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/raycast-ai-credits.json");
        let usage = reading(data, account(), now());
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("Pro+"));
        let window = &usage.windows[0];
        assert_eq!(window.kind, Kind::Credits);
        assert_eq!(window.used_fraction, 0.25);
        assert_eq!(
            window.resets_at,
            DateTime::parse_from_rfc3339("2026-07-01T00:00:00Z")
                .ok()
                .map(|d| d.to_utc())
        );
        assert!(!window.reports_length);
    }

    // RaycastAITests.noFigures
    #[test]
    fn no_figures() {
        for text in [
            r#"{"remaining_balance_credits":50}"#,
            r#"{"remaining_balance_credits":0,"total_balance_credits":0}"#,
            r#"{"remaining_balance_credits":-1,"total_balance_credits":100}"#,
        ] {
            let usage = reading(text.as_bytes(), account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::NoLimitsReported
                }
            );
        }
    }

    // RaycastAITests.cookies
    #[test]
    fn cookie_metadata() {
        let cookies = match META.credential {
            Credential::SessionCookie { host, cookies } => {
                assert_eq!(host, "www.raycast.com");
                cookies
            }
            _ => &[],
        };
        assert_eq!(cookies, ["__raycast_session", "csrf_token"]);
    }

    // RaycastAITests.unreadable
    #[test]
    fn unreadable() {
        for text in ["not json", "[]"] {
            let usage = reading(text.as_bytes(), account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }
}

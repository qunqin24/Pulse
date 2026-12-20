use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;

pub struct OpenCodeGo;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::OpenCodeGo,
    display_name: "OpenCode Go",
    billing: Billing::Subscription,
    icon_resource: "opencode",
    credential: Credential::ApiKey { optional: true },
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::ApiKey,
        UsageSource::BrowserSession,
    ],
    sites: &[],
    setup_slug: "opencode-go",
    discovery_paths: &[".local/share/opencode/auth.json"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://opencode.ai/zen/go/v1/usage";

#[derive(Deserialize)]
struct Reply {
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    rolling: Option<Window>,
    weekly: Option<Window>,
    monthly: Option<Window>,
}

#[derive(Deserialize)]
struct Window {
    status: Option<String>,
    percent: Option<f64>,
    #[serde(rename = "resetsAt")]
    resets_at: Option<String>,
}

#[derive(Deserialize)]
struct Failure {
    error: Option<Detail>,
}

#[derive(Deserialize)]
struct Detail {
    #[serde(rename = "type")]
    kind: Option<String>,
}

fn is_entitlement_error(body: &[u8]) -> bool {
    serde_json::from_slice::<Failure>(body)
        .ok()
        .and_then(|failure| failure.error)
        .and_then(|detail| detail.kind)
        .is_some_and(|kind| kind == "EntitlementError")
}

/// Why the usage endpoint said no, or `None` for a 200.
fn refusal(status: u16, body: &[u8]) -> Option<Unavailability> {
    match status {
        200 => None,
        403 if is_entitlement_error(body) => Some(Unavailability::NoPlan),
        401 | 403 => Some(Unavailability::ApiKeyRefused),
        429 => Some(Unavailability::RateLimited),
        _ => Some(Unavailability::ServerError),
    }
}

/// Per call; stamps carry milliseconds or bare seconds.
fn date(text: &str) -> Option<Instant> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

/// Shortest window first.
fn windows(reply: &Reply) -> Vec<UsageWindow> {
    let Some(usage) = reply.usage.as_ref() else {
        return vec![];
    };
    [
        window(
            usage.rolling.as_ref(),
            "rolling",
            Kind::FiveHour,
            5 * 3_600,
            true,
        ),
        window(
            usage.weekly.as_ref(),
            "weekly",
            Kind::Weekly,
            7 * 86_400,
            true,
        ),
        // A month is not thirty days: the length only orders the row.
        window(
            usage.monthly.as_ref(),
            "monthly",
            Kind::Monthly,
            30 * 86_400,
            false,
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn window(
    reported: Option<&Window>,
    id: &str,
    kind: Kind,
    seconds: i64,
    reports_length: bool,
) -> Option<UsageWindow> {
    let reported = reported?;
    let percent = reported.percent?;
    let mut window = UsageWindow::new(
        id,
        kind,
        (percent / 100.).clamp(0., 1.),
        seconds,
        reported.resets_at.as_deref().and_then(date),
    );
    window.reports_length = reports_length;
    // The provider's verdict, not inferred; anything but "ok" is spent.
    window.is_exhausted = reported.status.as_deref().unwrap_or("ok").to_lowercase() != "ok";
    Some(window)
}

#[async_trait]
impl UsageProvider for OpenCodeGo {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        // Only the key route is ported; the console session is a later phase.
        if ctx.source == UsageSource::BrowserSession {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        }
        let Some(key) = ctx.credential.as_deref().filter(|key| !key.is_empty()) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let mut request = Request::get(ENDPOINT);
        request
            .headers
            .insert("Authorization".into(), format!("Bearer {key}"));
        let reply = match ctx.env.http.send(request).await {
            Ok(reply) => reply,
            Err(_) => {
                return ProviderUsage::unavailable(ctx.account, Unavailability::Unreachable);
            }
        };
        if let Some(reason) = refusal(reply.status, &reply.body) {
            return ProviderUsage::unavailable(ctx.account, reason);
        }
        let Ok(decoded) = serde_json::from_slice::<Reply>(&reply.body) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::UnreadableReply);
        };
        let windows = windows(&decoded);
        if windows.is_empty() {
            return ProviderUsage::unavailable(ctx.account, Unavailability::NoLimitsReported);
        }
        let mut usage = ProviderUsage::new(ctx.account, State::Live, Some(ctx.env.clock.now()));
        usage.windows = windows;
        usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: &str = r#"{
      "usage": {
        "rolling": { "status": "ok", "percent": 42.5, "resetsAt": "2026-09-26T18:00:00.000Z" },
        "weekly": { "status": "ok", "percent": 10, "resetsAt": "2026-10-01T00:00:00.000Z" },
        "monthly": { "status": "ok", "percent": 5, "resetsAt": "2026-10-01T00:00:00Z" }
      }
    }"#;
    const PARTIAL: &str = r#"{
      "usage": {
        "rolling": { "status": "ok", "percent": 12, "resetsAt": "2026-09-26T18:00:00.000Z" },
        "weekly": { "status": "ok", "resetsAt": "2026-10-01T00:00:00.000Z" }
      }
    }"#;
    const EMPTY: &str = r#"{ "usage": {} }"#;
    const BLOCKED: &str = r#"{
      "usage": {
        "rolling": { "status": "rate_limited", "percent": 8, "resetsAt": "2026-09-26T18:00:00.000Z" }
      }
    }"#;

    fn decode(json: &str) -> Result<Reply, serde_json::Error> {
        serde_json::from_str(json)
    }

    // OpenCodeGoParsingTests.normalReply
    #[test]
    fn normal_reply() {
        let reply = decode(NORMAL).unwrap();
        let windows = windows(&reply);
        let ids: Vec<&str> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["rolling", "weekly", "monthly"]);
        let kinds: Vec<Kind> = windows.iter().map(|w| w.kind).collect();
        assert_eq!(kinds, [Kind::FiveHour, Kind::Weekly, Kind::Monthly]);
        assert!((windows[0].used_fraction - 0.425).abs() < 0.000_001);
        assert!((windows[1].used_fraction - 0.10).abs() < 0.000_001);
        assert!((windows[2].used_fraction - 0.05).abs() < 0.000_001);
        assert!(windows.iter().all(|w| !w.is_exhausted));
        let lengths: Vec<bool> = windows.iter().map(|w| w.reports_length).collect();
        assert_eq!(lengths, [true, true, false]);
        assert_eq!(
            windows[0].resets_at,
            Some("2026-09-26T18:00:00Z".parse::<Instant>().unwrap())
        );
        assert_eq!(
            windows[2].resets_at,
            Some("2026-10-01T00:00:00Z".parse::<Instant>().unwrap())
        );
    }

    // OpenCodeGoParsingTests.partialReplyDropsOnlyTheMissingWindow
    #[test]
    fn partial_reply_drops_only_the_missing_window() {
        let windows = windows(&decode(PARTIAL).unwrap());
        let ids: Vec<&str> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["rolling"]);
        assert!((windows[0].used_fraction - 0.12).abs() < 0.000_001);
    }

    // OpenCodeGoParsingTests.emptyUsageBlockDrawsNothing
    #[test]
    fn empty_usage_block_draws_nothing() {
        assert!(windows(&decode(EMPTY).unwrap()).is_empty());
    }

    // OpenCodeGoParsingTests.noUsageKeyDrawsNothing
    #[test]
    fn no_usage_key_draws_nothing() {
        assert!(windows(&decode("{}").unwrap()).is_empty());
    }

    // OpenCodeGoParsingTests.nonOkStatusIsExhausted
    #[test]
    fn non_ok_status_is_exhausted() {
        let windows = windows(&decode(BLOCKED).unwrap());
        let rolling = windows.iter().find(|w| w.id == "rolling").unwrap();
        assert!((rolling.used_fraction - 0.08).abs() < 0.000_001);
        assert!(rolling.is_exhausted);
    }

    // OpenCodeGoParsingTests.missingStatusDefaultsToOK
    #[test]
    fn missing_status_defaults_to_ok() {
        let reply =
            decode(r#"{"usage":{"rolling":{"percent":1,"resetsAt":"2026-09-26T18:00:00.000Z"}}}"#)
                .unwrap();
        let windows = windows(&reply);
        assert!(!windows.first().unwrap().is_exhausted);
    }

    // OpenCodeGoParsingTests.garbageReplyFailsToDecode
    #[test]
    fn garbage_reply_fails_to_decode() {
        assert!(decode("not json at all").is_err());
    }

    // OpenCodeGoParsingTests.entitlementIsNoPlan
    #[test]
    fn entitlement_is_no_plan() {
        let entitlement = br#"{"type":"error","error":{"type":"EntitlementError","message":"OpenCode Go subscription required."}}"#;
        let unauthorized =
            br#"{"type":"error","error":{"type":"AuthError","message":"Unauthorized"}}"#;
        assert_eq!(refusal(403, entitlement), Some(Unavailability::NoPlan));
        assert_eq!(
            refusal(401, unauthorized),
            Some(Unavailability::ApiKeyRefused)
        );
        assert_eq!(refusal(403, b"<html>"), Some(Unavailability::ApiKeyRefused));
        assert_eq!(refusal(429, b""), Some(Unavailability::RateLimited));
        assert_eq!(refusal(200, b""), None);
    }
}

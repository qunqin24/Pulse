use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;

pub struct Abacus;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Abacus,
    display_name: "Abacus AI",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::SessionCookie {
        host: "abacus.ai",
        cookies: &["sessionid|session_id|session_token|auth_token|access_token"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "abacus",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const POINTS_URL: &str = "https://apps.abacus.ai/api/_getOrganizationComputePoints";
const BILLING_URL: &str = "https://apps.abacus.ai/api/_getBillingInfo";
const COOKIE_NAMES: [&str; 1] = ["sessionid|session_id|session_token|auth_token|access_token"];

fn is_space(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
            ))
}

fn trim_spaces(value: &str) -> &str {
    value.trim_matches(is_space)
}

/// ProviderProfile.keep for a named cookie list (no whole-session form here).
fn keep_cookie(header: &str, names: &[&str]) -> Option<String> {
    let first = *names.first()?;
    let required: Vec<&str> = first.split('|').collect();
    let patterns: Vec<&str> = names.iter().flat_map(|n| n.split('|')).collect();
    let matches = |name: &str, pattern: &str| -> bool {
        if let Some(prefix) = pattern.strip_suffix('*') {
            !prefix.is_empty()
                && name.starts_with(prefix)
                && name.chars().count() > prefix.chars().count()
        } else {
            name == pattern
        }
    };
    let mut pairs: Vec<(String, String)> = Vec::new();
    for part in header.split(';') {
        let trimmed = trim_spaces(part);
        let Some(equals) = trimmed.find('=') else {
            continue;
        };
        let name = &trimmed[..equals];
        let value = &trimmed[equals + 1..];
        if !value.is_empty() && patterns.iter().any(|p| matches(name, p)) {
            pairs.push((name.to_owned(), value.to_owned()));
        }
    }
    if !pairs
        .iter()
        .any(|(name, _)| required.iter().any(|p| matches(name, p)))
    {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let kept: Vec<String> = pairs
        .into_iter()
        .filter(|(name, _)| seen.insert(name.clone()))
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    Some(kept.join("; "))
}

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|s| !s.is_empty())?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|d| d.to_utc())
}

#[derive(Deserialize)]
struct Envelope<Payload> {
    success: Option<bool>,
    result: Option<Payload>,
    error: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Points {
    total_compute_points: Option<f64>,
    compute_points_left: Option<f64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BillingInfo {
    next_billing_date: Option<String>,
    current_tier: Option<String>,
}

fn payload<Payload: serde::de::DeserializeOwned>(data: &[u8]) -> Result<Payload, Unavailability> {
    let envelope: Envelope<Payload> =
        serde_json::from_slice(data).map_err(|_| Unavailability::UnreadableReply)?;
    if envelope.success == Some(true) {
        if let Some(result) = envelope.result {
            return Ok(result);
        }
    }
    if envelope.success != Some(false) {
        return Err(Unavailability::UnreadableReply);
    }
    let error = envelope.error.unwrap_or_default().to_lowercase();
    const SIGNED_OUT: [&str; 7] = [
        "expired",
        "session",
        "login",
        "authenticate",
        "unauthorized",
        "unauthenticated",
        "forbidden",
    ];
    Err(if SIGNED_OUT.iter().any(|needle| error.contains(needle)) {
        Unavailability::SessionExpired
    } else {
        Unavailability::ServerError
    })
}

fn reading(
    points: &[u8],
    billing: Option<&[u8]>,
    account: pulse_model::AccountKey,
    now: Instant,
) -> ProviderUsage {
    let points: Points = match payload(points) {
        Ok(value) => value,
        Err(reason) => return ProviderUsage::unavailable(account, reason),
    };
    let (Some(total), Some(left)) = (points.total_compute_points, points.compute_points_left)
    else {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    };
    if !total.is_finite() || !left.is_finite() || total <= 0.0 {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let plan: Option<BillingInfo> = billing.and_then(|data| payload(data).ok());
    let used = (total - left).max(0.0) / total;
    let mut window = UsageWindow::new(
        "abacus.credits",
        Kind::Credits,
        used,
        30 * 86_400,
        parse_date(plan.as_ref().and_then(|p| p.next_billing_date.as_deref())),
    );
    window.reports_length = false;
    window.is_exhausted = left <= 0.0;
    let tier = plan.and_then(|p| p.current_tier).and_then(|tier| {
        let trimmed = trim_spaces(&tier);
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    });
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = vec![window];
    usage.plan = tier;
    usage
}

fn request(url: &str, method: &str, cookie: &str) -> Request {
    let mut request = Request::get(url);
    request.method = method.into();
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request.headers.insert("Cookie".into(), cookie.into());
    if method == "POST" {
        request
            .headers
            .insert("Content-Type".into(), "application/json".into());
        request.body = Some(b"{}".to_vec());
    }
    request
}

async fn send(
    ctx: &FetchContext<'_>,
    url: &str,
    method: &str,
    cookie: &str,
) -> Result<Vec<u8>, Unavailability> {
    let reply = ctx.env.http.send(request(url, method, cookie)).await?;
    if (300..400).contains(&reply.status) {
        return Err(Unavailability::SessionExpired);
    }
    profile_http::classify(reply, Unavailability::SessionExpired)
}

#[async_trait]
impl UsageProvider for Abacus {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx
            .trimmed_credential()
            .and_then(|raw| keep_cookie(raw, &COOKIE_NAMES))
        else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        // The two calls are made concurrently by Swift; replay expects them in
        // declaration order, so they are issued in that order here.
        let points = send(&ctx, POINTS_URL, "GET", &cookie).await;
        let billing = send(&ctx, BILLING_URL, "POST", &cookie).await;
        let points = match points {
            Ok(data) => data,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let billing = billing.ok();
        reading(
            &points,
            billing.as_deref(),
            ctx.account,
            ctx.env.clock.now(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::AccountKey;

    const POINTS: &[u8] =
        include_bytes!("../../../../../Tests/PulseTests/Fixtures/abacus-compute-points.json");
    const BILLING: &[u8] =
        include_bytes!("../../../../../Tests/PulseTests/Fixtures/abacus-billing-info.json");
    const NOW: &str = "2026-12-20T08:00:00.000Z";

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::Abacus)
    }
    fn now() -> Instant {
        chrono::DateTime::parse_from_rfc3339(NOW)
            .expect("date")
            .to_utc()
    }

    // AbacusTests.credits, AbacusTests.noBilling
    #[test]
    fn credits_and_billing() {
        let usage = reading(POINTS, Some(BILLING), account(), now());
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("Pro"));
        assert_eq!(usage.windows.len(), 1);
        let window = usage.windows.first().expect("window");
        assert_eq!(window.kind, Kind::Credits);
        assert_eq!(window.used_fraction, 0.25);
        assert_eq!(window.resets_at, parse_date(Some("2026-10-01T00:00:00Z")));
        assert!(!window.reports_length);
        assert!(!window.is_exhausted);
        for billing in [
            None,
            Some(&br#"{"success":false,"error":"Something broke"}"#[..]),
            Some(&b"not json"[..]),
        ] {
            let usage = reading(POINTS, billing, account(), now());
            assert_eq!(usage.state, State::Live);
            assert_eq!(usage.plan, None);
            assert_eq!(usage.windows[0].resets_at, None);
            assert!(!usage.windows[0].reports_length);
        }
    }

    // AbacusTests.refusals, AbacusTests.unreadable
    #[test]
    fn envelope_errors() {
        for (error, reason) in [
            (
                "Session expired, please login again",
                Unavailability::SessionExpired,
            ),
            ("Unauthorized", Unavailability::SessionExpired),
            ("Internal error", Unavailability::ServerError),
        ] {
            let data = format!(r#"{{"success":false,"error":"{error}"}}"#);
            let usage = reading(data.as_bytes(), None, account(), now());
            assert_eq!(usage.state, State::Unavailable { reason });
        }
        for json in ["not json", r#"{"success":true}"#, r#"{"result":{}}"#] {
            let usage = reading(json.as_bytes(), None, account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // AbacusTests.noFigures, AbacusTests.exhausted
    #[test]
    fn figures() {
        for result in [
            r#""totalComputePoints":0,"computePointsLeft":0"#,
            r#""totalComputePoints":1000"#,
            r#""computePointsLeft":750"#,
        ] {
            let data = format!(r#"{{"success":true,"result":{{{result}}}}}"#);
            let usage = reading(data.as_bytes(), None, account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::NoLimitsReported
                }
            );
        }
        let data = br#"{"success":true,"result":{"totalComputePoints":500,"computePointsLeft":0}}"#;
        let usage = reading(data, None, account(), now());
        assert_eq!(usage.windows[0].used_fraction, 1.0);
        assert!(usage.windows[0].is_exhausted);
    }
}

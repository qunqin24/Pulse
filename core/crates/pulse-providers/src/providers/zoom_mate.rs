use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::{Env, Request};
use serde::Deserialize;
use std::collections::BTreeSet;
use url::Url;

pub struct ZoomMate;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::ZoomMate,
    display_name: "ZoomMate",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::SessionCookie {
        host: "zoom.us",
        cookies: COOKIES,
    },
    brand_colour: Some(0x0B5CFF),
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "zoommate",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const COOKIES: &[&str] = &["_zm_ssid", "cf_clearance"];
const HOSTS: &[&str] = &["ai.zoom.us", "zoommate.zoom.us"];
const ORIGIN: &str = "https://zoommate.zoom.us";

#[async_trait]
impl UsageProvider for ZoomMate {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx
            .trimmed_credential()
            .and_then(|header| keep_cookies(header, COOKIES))
        else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let mut last = Unavailability::Unreachable;
        for host in HOSTS {
            match status(host, &cookie, ctx.env).await {
                Ok(data) => {
                    return match reading(&data, &ctx.account, ctx.env.clock.now()) {
                        Ok(usage) => usage,
                        Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
                    };
                }
                Err(reason)
                    if matches!(
                        reason,
                        Unavailability::Unreachable | Unavailability::ServerError
                    ) =>
                {
                    last = reason;
                }
                Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
            }
        }
        ProviderUsage::unavailable(ctx.account, last)
    }
}

fn trim_whitespaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
            )
    })
}

fn keep_cookies(header: &str, names: &[&str]) -> Option<String> {
    let first = names.first()?;
    let required: Vec<&str> = first.split('|').collect();
    let patterns: Vec<&str> = names.iter().flat_map(|name| name.split('|')).collect();
    let matches = |name: &str, pattern: &str| {
        if let Some(prefix) = pattern.strip_suffix('*') {
            !prefix.is_empty()
                && name.starts_with(prefix)
                && name.chars().count() > prefix.chars().count()
        } else {
            name == pattern
        }
    };
    let pairs: Vec<(String, String)> = header
        .split(';')
        .filter(|part| !part.is_empty())
        .filter_map(|part| {
            let trimmed = trim_whitespaces(part);
            let (name, value) = trimmed.split_once('=')?;
            let allowed = patterns.iter().any(|pattern| matches(name, pattern));
            (allowed && !value.is_empty()).then(|| (name.to_owned(), value.to_owned()))
        })
        .collect();
    if !pairs
        .iter()
        .any(|(name, _)| required.iter().any(|pattern| matches(name, pattern)))
    {
        return None;
    }
    let mut seen = BTreeSet::new();
    let kept: Vec<String> = pairs
        .into_iter()
        .filter(|(name, _)| seen.insert(name.clone()))
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    Some(kept.join("; "))
}

async fn status(host: &str, cookie: &str, env: &Env) -> Result<Vec<u8>, Unavailability> {
    let mut login = Url::parse(&format!("https://{host}/ai-computer/api/v1/login/"))
        .map_err(|_| Unavailability::UnreadableReply)?;
    login
        .query_pairs_mut()
        .append_pair("continue", &format!("{ORIGIN}/"));
    let status_url = format!("https://{host}/ai-computer/api/v1/credits/status");

    let data = get(login.as_str(), cookie, None, env).await?;
    let token = token(&data)?;
    get(&status_url, cookie, Some(&token), env).await
}

async fn get(
    url: &str,
    cookie: &str,
    token: Option<&str>,
    env: &Env,
) -> Result<Vec<u8>, Unavailability> {
    let mut request = Request::get(url);
    request
        .headers
        .insert("Accept".into(), "application/json, text/plain, */*".into());
    request.headers.insert("Origin".into(), ORIGIN.into());
    request.headers.insert("Referer".into(), ORIGIN.into());
    request.headers.insert("Cookie".into(), cookie.into());
    if let Some(token) = token {
        request
            .headers
            .insert("Authorization".into(), format!("Bearer {token}"));
    }
    let reply = match env.http.send(request).await {
        Ok(reply) => reply,
        Err(reason) => return Err(reason),
    };
    if (300..400).contains(&reply.status) {
        return Err(Unavailability::SessionExpired);
    }
    profile_http::classify(reply, Unavailability::SessionExpired)
}

#[derive(Deserialize)]
struct Login {
    success: Option<bool>,
    data: Option<LoginPayload>,
}

#[derive(Deserialize)]
struct LoginPayload {
    nak: Option<String>,
}

fn token(data: &[u8]) -> Result<String, Unavailability> {
    let login: Login = serde_json::from_slice(data).map_err(|_| Unavailability::UnreadableReply)?;
    if let Some(nak) = login.data.and_then(|data| data.nak) {
        let trimmed = nak.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_owned());
        }
    }
    Err(if login.success == Some(false) {
        Unavailability::SessionExpired
    } else {
        Unavailability::UnreadableReply
    })
}

#[derive(Deserialize)]
struct Reply {
    data: Option<ReplyPayload>,
}

#[derive(Deserialize)]
struct ReplyPayload {
    #[serde(rename = "credit_status")]
    credit_status: Option<Status>,
}

#[derive(Deserialize)]
struct Status {
    #[serde(rename = "budget_cap")]
    budget_cap: Option<f64>,
    #[serde(rename = "used_credit")]
    used_credit: Option<f64>,
    #[serde(rename = "remaining_credit")]
    remaining_credit: Option<f64>,
    #[serde(rename = "allow_overage")]
    allow_overage: Option<bool>,
    #[serde(rename = "cycle_start_date")]
    cycle_start_date: Option<f64>,
    #[serde(rename = "cycle_end_date")]
    cycle_end_date: Option<f64>,
    #[serde(rename = "is_quota_available")]
    is_quota_available: Option<bool>,
    #[serde(rename = "is_unlimited")]
    is_unlimited: Option<bool>,
}

fn reading(
    data: &[u8],
    account: &AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    let reply: Reply = serde_json::from_slice(data).map_err(|_| Unavailability::UnreadableReply)?;
    let status = reply
        .data
        .and_then(|data| data.credit_status)
        .ok_or(Unavailability::UnreadableReply)?;

    if status.is_unlimited == Some(true) {
        return Err(Unavailability::NoLimitsReported);
    }
    let cap = status
        .budget_cap
        .filter(|cap| cap.is_finite() && *cap > 0.)
        .ok_or(Unavailability::NoLimitsReported)?;
    let used = status
        .used_credit
        .or_else(|| status.remaining_credit.map(|remaining| cap - remaining))
        .filter(|used| used.is_finite() && *used >= 0.)
        .ok_or(Unavailability::NoLimitsReported)?;

    let start = date(status.cycle_start_date);
    let end = date(status.cycle_end_date);
    let stated = match (start, end) {
        (Some(start), Some(end)) => {
            let seconds = ((end - start) / 1_000.).trunc();
            if seconds.is_finite() && seconds > 0. && seconds <= i64::MAX as f64 {
                Some(seconds as i64)
            } else {
                None
            }
        }
        _ => None,
    };
    let fraction = used / cap;
    let resets_at = end.and_then(|milliseconds| instant_from_seconds(milliseconds / 1_000.));
    let mut window = UsageWindow::new(
        "zoommate.credits",
        Kind::Credits,
        fraction,
        stated.unwrap_or(30 * 86_400),
        resets_at,
    );
    window.reports_length = stated.is_some();
    window.is_exhausted = status.is_quota_available == Some(false)
        || (fraction >= 1. && status.allow_overage != Some(true));
    window.reports_exhaustion =
        status.is_quota_available.is_some() || status.allow_overage.is_some();

    let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(now));
    usage.windows = vec![window];
    Ok(usage)
}

fn date(milliseconds: Option<f64>) -> Option<f64> {
    milliseconds.filter(|value| value.is_finite() && *value > 0.)
}

fn instant_from_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() || seconds <= 0. {
        return None;
    }
    let whole = seconds.trunc();
    if whole > i64::MAX as f64 {
        return None;
    }
    let mut secs = whole as i64;
    let mut nanos = ((seconds - whole) * 1_000_000_000.).round() as i64;
    if nanos >= 1_000_000_000 {
        nanos -= 1_000_000_000;
        secs = secs.checked_add(1)?;
    }
    if nanos < 0 {
        return None;
    }
    DateTime::<Utc>::from_timestamp(secs, u32::try_from(nanos).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> AccountKey {
        AccountKey::primary(ProviderId::ZoomMate)
    }

    // ZoomMateTests.token, ZoomMateTests.tokenFailure
    #[test]
    fn exchanges_login_for_token() {
        let fixture = include_str!("../../../../../Tests/PulseTests/Fixtures/zoommate-login.json");
        assert_eq!(token(fixture.as_bytes()), Ok("fake-minted-jwt".to_owned()));
        assert_eq!(
            token(br#"{"success":false}"#),
            Err(Unavailability::SessionExpired)
        );
        assert_eq!(
            token(br#"{"success":true,"data":{"nak":""}}"#),
            Err(Unavailability::UnreadableReply)
        );
        assert_eq!(token(b"<html>"), Err(Unavailability::UnreadableReply));
        assert_eq!(
            token(br#"{"success":true,"data":{"nak":"  minted \n"}}"#),
            Ok("minted".to_owned())
        );
    }

    // ZoomMateTests.credits, noStart, fromRemaining, overage, noFigures, unreadable
    #[test]
    fn reads_credit_status_variants() {
        let fixture =
            include_str!("../../../../../Tests/PulseTests/Fixtures/zoommate-credits-status.json");
        let now = DateTime::from_timestamp(0, 0).unwrap();
        let usage = reading(fixture.as_bytes(), &key(), now).unwrap();
        let window = &usage.windows[0];
        assert_eq!(usage.windows.len(), 1);
        assert_eq!(window.kind, Kind::Credits);
        assert_eq!(window.used_fraction, 678.0 / 12_345.0);
        assert_eq!(window.window_seconds, 2_678_399);
        assert!(window.reports_length);
        assert_eq!(window.resets_at.unwrap().timestamp(), 1_896_134_399);
        assert!(!window.is_exhausted);
        assert!(window.reports_exhaustion);

        let no_start = br#"{"data":{"credit_status":{"budget_cap":100,"used_credit":10,"cycle_end_date":1896134399000}}}"#;
        let usage = reading(no_start, &key(), now).unwrap();
        assert!(!usage.windows[0].reports_length);
        assert_eq!(
            usage.windows[0].resets_at.unwrap().timestamp(),
            1_896_134_399
        );

        let from_remaining =
            br#"{"data":{"credit_status":{"budget_cap":200,"remaining_credit":150}}}"#;
        let usage = reading(from_remaining, &key(), now).unwrap();
        assert_eq!(usage.windows[0].used_fraction, 0.25);

        for (allowed, exhausted) in [(false, true), (true, false)] {
            let body = format!(
                r#"{{"data":{{"credit_status":{{"budget_cap":100,"used_credit":120,"allow_overage":{allowed}}}}}}}"#
            );
            let usage = reading(body.as_bytes(), &key(), now).unwrap();
            assert_eq!(usage.windows[0].used_fraction, 1.2);
            assert_eq!(usage.windows[0].is_exhausted, exhausted);
        }
        for fields in [
            r#""budget_cap":100,"used_credit":10,"is_unlimited":true"#,
            r#""budget_cap":0,"used_credit":10"#,
            r#""used_credit":10"#,
            r#""budget_cap":100"#,
            r#""budget_cap":100,"used_credit":-5"#,
        ] {
            let body = format!(r#"{{"data":{{"credit_status":{{{fields}}}}}}}"#);
            assert!(matches!(
                reading(body.as_bytes(), &key(), now),
                Err(Unavailability::NoLimitsReported)
            ));
        }
        for body in ["not json", "{}", r#"{"data":{}}"#] {
            assert!(matches!(
                reading(body.as_bytes(), &key(), now),
                Err(Unavailability::UnreadableReply)
            ));
        }
    }

    // ZoomMateTests.hosts, ZoomMateTests.missingSession
    #[test]
    fn hosts_and_cookie_filter() {
        assert_eq!(HOSTS, &["ai.zoom.us", "zoommate.zoom.us"]);
        assert_eq!(
            keep_cookies("cf_clearance=clear; _zm_ssid=abc; other=1", COOKIES).as_deref(),
            Some("cf_clearance=clear; _zm_ssid=abc")
        );
        assert_eq!(keep_cookies("cf_clearance=1", COOKIES), None);
        assert_eq!(keep_cookies("", COOKIES), None);
        let Credential::SessionCookie { host, cookies } = META.credential else {
            panic!("expected browser session");
        };
        assert_eq!(host, "zoom.us");
        assert_eq!(cookies, COOKIES);
    }
}

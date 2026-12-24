use crate::{Billing, Credential, FetchContext, ProviderMeta, Site, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Amounts, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::time::Duration;
use url::Url;

pub struct Helmcode;
static SITES: [Site; 2] = [
    Site {
        id: "cloud",
        name: "Helmcode Cloud",
        host: "cloud-api.helmcode.com",
        sign_in: "cloud.helmcode.com",
        cookies: &["__Host-session"],
    },
    Site {
        id: "nanBuilders",
        name: "NaN Builders",
        host: "nan.builders",
        sign_in: "cloud.nan.builders",
        cookies: &["(whole session)"],
    },
];
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Helmcode,
    display_name: "Helmcode",
    billing: Billing::Subscription,
    icon_resource: "helmcode",
    credential: Credential::SessionCookie {
        host: "cloud-api.helmcode.com",
        cookies: &["__Host-session"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &SITES,
    setup_slug: "helmcode",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const WHOLE_SESSION: &str = "(whole session)";
const ANALYTICS: &[&str] = &[
    "_ga",
    "_gid",
    "_gat",
    "_gcl",
    "_fbp",
    "_fbc",
    "_clck",
    "_clsk",
    "_hj",
    "_uet",
    "_tt_",
    "_ttp",
    "ajs_",
    "amp_",
    "mp_",
    "hm_",
    "hmaccount",
    "intercom-",
    "__stripe",
    "_rdt",
    "_pin",
];

fn trim_whitespace(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() && c != '\n' && c != '\r')
}

fn strip_prefix_ascii_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.get(..prefix.len())
        .filter(|start| start.eq_ignore_ascii_case(prefix))?;
    text.get(prefix.len()..)
}

#[derive(Deserialize)]
struct ImportedCookie {
    name: String,
    value: String,
    domain: String,
    #[serde(rename = "hostOnly")]
    host_only: bool,
    path: String,
    secure: bool,
}

impl ImportedCookie {
    fn domain_matches(host: &str, domain: &str, host_only: bool) -> bool {
        if domain.is_empty() {
            return false;
        }
        if host == domain {
            return true;
        }
        if host_only || !host.ends_with(&format!(".{domain}")) {
            return false;
        }
        let is_address = host.contains(':')
            || host
                .split('.')
                .filter(|part| !part.is_empty())
                .all(|part| part.chars().all(|character| character.is_numeric()));
        !is_address
    }

    fn path_matches(request: &str, cookie_path: &str) -> bool {
        let request = if request.is_empty() { "/" } else { request };
        if request == cookie_path {
            return true;
        }
        let Some(rest) = request.strip_prefix(cookie_path) else {
            return false;
        };
        cookie_path.ends_with('/') || rest.starts_with('/')
    }

    fn is_sent(&self, url: &str) -> bool {
        let Ok(parsed) = Url::parse(url) else {
            return false;
        };
        let Some(host) = parsed.host_str().map(str::to_lowercase) else {
            return false;
        };
        if host.is_empty() || (self.secure && parsed.scheme().to_lowercase() != "https") {
            return false;
        }
        Self::domain_matches(&host, &self.domain, self.host_only)
            && Self::path_matches(parsed.path(), &self.path)
    }
}

#[derive(Deserialize)]
struct ImportedSession {
    #[serde(rename = "pulseSession")]
    pulse_session: i64,
    cookies: Vec<ImportedCookie>,
}

/// A pasted `Cookie` header or a saved scoped browser session.
pub(crate) fn session_header(saved: &str, url: &str) -> Option<String> {
    let trimmed = saved.trim_matches(char::is_whitespace);
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.starts_with('{') {
        return Some(trimmed.to_owned());
    }
    let session: ImportedSession = serde_json::from_str(trimmed).ok()?;
    if session.pulse_session != 1 {
        return None;
    }
    let mut sent: Vec<(usize, &ImportedCookie)> = session
        .cookies
        .iter()
        .enumerate()
        .filter(|(_, cookie)| cookie.is_sent(url))
        .collect();
    sent.sort_by(|(left_index, left), (right_index, right)| {
        right
            .path
            .chars()
            .count()
            .cmp(&left.path.chars().count())
            .then_with(|| left_index.cmp(right_index))
    });
    if sent.is_empty() {
        return None;
    }
    let parts: Vec<String> = sent
        .into_iter()
        .map(|(_, cookie)| format!("{}={}", cookie.name, cookie.value))
        .collect();
    Some(parts.join("; "))
}

fn normalize_whole_session(header: &str) -> Option<String> {
    if header
        .chars()
        .any(|character| !(32..=126).contains(&(character as u32)))
    {
        return None;
    }
    let mut header = trim_whitespace(header);
    if let Some(rest) = strip_prefix_ascii_case(header, "cookie:") {
        header = trim_whitespace(rest);
    }
    if header.is_empty() || header.len() > 32_768 {
        return None;
    }
    let mut kept: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for pair in header.split(';') {
        let mut parts = pair.splitn(2, '=');
        let Some(name) = parts.next() else {
            continue;
        };
        let Some(value) = parts.next() else {
            continue;
        };
        let name = trim_whitespace(name);
        let value = trim_whitespace(value);
        if name.is_empty() || value.is_empty() {
            continue;
        }
        let lowered = name.to_lowercase();
        if ANALYTICS.iter().any(|prefix| lowered.starts_with(prefix)) {
            continue;
        }
        if value.contains(' ') || value.contains('\\') || name.contains(' ') {
            continue;
        }
        if !seen.insert(name.to_owned()) {
            continue;
        }
        kept.push(format!("{name}={value}"));
    }
    if kept.is_empty() {
        None
    } else {
        Some(kept.join("; "))
    }
}

fn matches_pattern(name: &str, pattern: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix('*') {
        !prefix.is_empty() && name.starts_with(prefix) && name.len() > prefix.len()
    } else {
        name == pattern
    }
}

/// `ProviderProfile.keep`: named cookies, or the whole session for NaN Builders.
fn keep(header: &str, names: &[&str]) -> Option<String> {
    if names.len() == 1 && names.first() == Some(&WHOLE_SESSION) {
        return normalize_whole_session(header);
    }
    let first = *names.first()?;
    let required: Vec<&str> = first.split('|').collect();
    let patterns: Vec<&str> = names.iter().flat_map(|name| name.split('|')).collect();
    let mut pairs: Vec<(String, String)> = Vec::new();
    for part in header.split(';') {
        let trimmed = trim_whitespace(part);
        let Some((name, value)) = trimmed.split_once('=') else {
            continue;
        };
        if !value.is_empty()
            && patterns
                .iter()
                .any(|pattern| matches_pattern(name, pattern))
        {
            pairs.push((name.to_owned(), value.to_owned()));
        }
    }
    if !pairs.iter().any(|(name, _)| {
        required
            .iter()
            .any(|pattern| matches_pattern(name, pattern))
    }) {
        return None;
    }
    let mut seen = BTreeSet::new();
    let kept: Vec<String> = pairs
        .into_iter()
        .filter(|(name, _)| seen.insert(name.clone()))
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    (!kept.is_empty()).then(|| kept.join("; "))
}

fn cookie_header(saved: &str, site: &Site, url: &str) -> Option<String> {
    let mut header = session_header(saved, url)?;
    if header
        .chars()
        .any(|character| !(32..=126).contains(&(character as u32)))
    {
        return None;
    }
    if let Some(rest) = strip_prefix_ascii_case(&header, "cookie:") {
        header = trim_whitespace(rest).to_owned();
    }
    keep(&header, site.cookies)
}

fn domain_of(site: &Site) -> &'static str {
    if site.id == "nanBuilders" {
        "nan.builders"
    } else {
        "helmcode.com"
    }
}

fn profile_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|text| !text.is_empty())?;
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn request(path: &str, domain: &str, cookie: &dyn Fn(&str) -> Option<String>) -> Request {
    let url = format!("https://cloud-api.{domain}{path}");
    let mut request = Request::get(url.clone());
    if let Some(value) = cookie(&url) {
        request.headers.insert("Cookie".into(), value);
    }
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request
        .headers
        .insert("Origin".into(), format!("https://cloud.{domain}"));
    request.headers.insert(
        "Referer".into(),
        format!("https://cloud.{domain}/dashboard"),
    );
    request
}

fn figure(value: Option<&Value>) -> Option<f64> {
    let Value::Number(number) = value? else {
        return None;
    };
    let value = number.as_f64()?;
    (value.is_finite() && value >= 0.0).then_some(value)
}

struct Credits {
    allowance: f64,
    used: f64,
    remaining: Option<f64>,
    pack_credits: Option<f64>,
    period_start: Option<Instant>,
    period_end: Option<Instant>,
}

enum CreditsAnswer {
    Metered(Credits),
    NotMetered,
    Unreadable,
}

fn credits_read(data: &[u8]) -> CreditsAnswer {
    let root = match serde_json::from_slice::<Value>(data) {
        Ok(Value::Object(root)) => root,
        _ => return CreditsAnswer::Unreadable,
    };
    let Some(Value::Bool(enabled)) = root.get("enabled") else {
        return CreditsAnswer::Unreadable;
    };
    if !*enabled {
        return CreditsAnswer::NotMetered;
    }
    let Some(allowance) = figure(root.get("allowanceCredits")) else {
        return CreditsAnswer::Unreadable;
    };
    let Some(used) = figure(root.get("usedCredits")) else {
        return CreditsAnswer::Unreadable;
    };
    let date =
        |key: &str| -> Option<Instant> { profile_date(root.get(key).and_then(Value::as_str)) };
    CreditsAnswer::Metered(Credits {
        allowance,
        used,
        remaining: figure(root.get("remainingCredits")),
        pack_credits: figure(root.get("packCredits")),
        period_start: date("periodStart"),
        period_end: date("periodEnd"),
    })
}

fn credits_reading(
    credits: Credits,
    account: AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    if credits.allowance <= 0.0 {
        return Err(Unavailability::NoLimitsReported);
    }
    let mut seconds = 30 * 86_400;
    let mut stated = false;
    if let (Some(start), Some(end)) = (credits.period_start, credits.period_end) {
        if end > start {
            let rounded = ((end - start).num_milliseconds() as f64 / 1000.0).round();
            if rounded.is_finite() && rounded >= i64::MIN as f64 && rounded <= i64::MAX as f64 {
                if let Some(length) = UsageWindow::length(rounded as i64, 1) {
                    seconds = length;
                    stated = true;
                }
            }
        }
    }
    let spent = credits
        .remaining
        .map(|remaining| remaining <= 0.0)
        .unwrap_or(false)
        && credits.pack_credits.unwrap_or(0.0) <= 0.0;
    let reports_exhaustion =
        credits.remaining.is_some() || credits.pack_credits.unwrap_or(0.0) > 0.0;
    let mut window = UsageWindow::new(
        "helmcode.credits",
        Kind::Credits,
        credits.used / credits.allowance,
        seconds,
        credits.period_end,
    );
    window.reports_length = stated;
    window.is_exhausted = spent;
    window.reports_exhaustion = reports_exhaustion;
    window.amounts = Some(Amounts {
        used: credits.used,
        remaining: credits.remaining,
        limit: credits.allowance,
        currency: None,
    });
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = vec![window];
    Ok(usage)
}

#[derive(Deserialize)]
struct Quota {
    models: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    model: String,
    cap: Option<f64>,
    #[serde(rename = "tokensUsed")]
    tokens_used: Option<f64>,
    remaining: Option<f64>,
    #[serde(rename = "periodEnd")]
    period_end: Option<String>,
    #[serde(rename = "windowHours")]
    window_hours: Option<i64>,
}

fn is_premium(data: &[u8]) -> bool {
    let Ok(Value::Object(root)) = serde_json::from_slice::<Value>(data) else {
        return false;
    };
    let Some(Value::Object(subscription)) = root.get("subscription") else {
        return false;
    };
    matches!(subscription.get("premium"), Some(Value::Bool(true)))
}

fn quota_reading(
    data: &[u8],
    premium: bool,
    account: AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    let quota: Quota = serde_json::from_slice(data).map_err(|_| Unavailability::UnreadableReply)?;
    let mut windows = Vec::new();
    for model in quota.models {
        let Some(cap) = model.cap.filter(|cap| cap.is_finite() && *cap > 0.0) else {
            continue;
        };
        let Some(used) = model
            .tokens_used
            .filter(|used| used.is_finite() && *used >= 0.0)
        else {
            continue;
        };
        let (kind, seconds, stated) = if let Some(hours) = model.window_hours {
            if !premium {
                continue;
            }
            let Some(length) = UsageWindow::length(hours, 3_600) else {
                continue;
            };
            let kind = if length == 5 * 3_600 {
                Kind::FiveHour
            } else {
                Kind::Other { seconds: length }
            };
            (kind, length, true)
        } else {
            (Kind::Monthly, 30 * 86_400, false)
        };
        let mut window = UsageWindow::new(
            format!("helmcode.model.{}", model.model),
            kind,
            used / cap,
            seconds,
            profile_date(model.period_end.as_deref()),
        );
        window.scope = Some(model.model);
        window.reports_length = stated;
        window.is_exhausted = model.remaining.is_some_and(|remaining| remaining <= 0.0);
        windows.push(window);
    }
    if windows.is_empty() {
        return Err(Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    Ok(usage)
}

async fn data(ctx: &FetchContext<'_>, request: Request) -> Result<Vec<u8>, Unavailability> {
    let reply = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(_) => return Err(Unavailability::Unreachable),
    };
    profile_http::classify(reply, Unavailability::SessionExpired)
}

#[async_trait]
impl UsageProvider for Helmcode {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        use Unavailability::*;
        let Some(saved) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, SessionMissing);
        };
        let Some(site) = ctx.site.or_else(|| SITES.first()) else {
            return ProviderUsage::unavailable(ctx.account, SessionMissing);
        };
        let domain = domain_of(site);
        let credits_url = format!("https://cloud-api.{domain}/api/usage/credits");
        if cookie_header(saved, site, &credits_url).is_none() {
            return ProviderUsage::unavailable(ctx.account, SessionMissing);
        }
        let cookie = |url: &str| cookie_header(saved, site, url);
        let reply = match ctx
            .env
            .http
            .send(request("/api/usage/credits", domain, &cookie))
            .await
        {
            Ok(reply) => reply,
            Err(_) => return ProviderUsage::unavailable(ctx.account, Unreachable),
        };
        if reply.status != 404 {
            let body = match profile_http::classify(reply, SessionExpired) {
                Ok(body) => body,
                Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
            };
            match credits_read(&body) {
                CreditsAnswer::Unreadable => {
                    return ProviderUsage::unavailable(ctx.account, UnreadableReply);
                }
                CreditsAnswer::Metered(credits) => {
                    let result = credits_reading(credits, ctx.account.clone(), ctx.env.clock.now());
                    return result
                        .unwrap_or_else(|reason| ProviderUsage::unavailable(ctx.account, reason));
                }
                CreditsAnswer::NotMetered => {}
            }
        }
        let quota = match data(&ctx, request("/api/usage/quota", domain, &cookie)).await {
            Ok(data) => data,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let mut billing = request("/api/billing", domain, &cookie);
        billing.timeout = Duration::from_secs(5);
        let premium = match data(&ctx, billing).await {
            Ok(data) => is_premium(&data),
            Err(_) => false,
        };
        let result = quota_reading(&quota, premium, ctx.account.clone(), ctx.env.clock.now());
        result.unwrap_or_else(|reason| ProviderUsage::unavailable(ctx.account, reason))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREDITS: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/helmcode-credits.json");
    const QUOTA: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/helmcode-quota.json");
    const BILLING: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/helmcode-billing-premium.json");

    fn fixed_now() -> Instant {
        DateTime::parse_from_rfc3339("2026-12-20T08:00:00.000Z")
            .map(|date| date.with_timezone(&Utc))
            .unwrap_or_default()
    }

    fn site(id: &str) -> Option<&'static Site> {
        SITES.iter().find(|site| site.id == id)
    }

    fn credits(json: &str) -> Result<ProviderUsage, Unavailability> {
        match credits_read(json.as_bytes()) {
            CreditsAnswer::Metered(credits) => credits_reading(
                credits,
                AccountKey::primary(ProviderId::Helmcode),
                fixed_now(),
            ),
            CreditsAnswer::Unreadable => Err(Unavailability::UnreadableReply),
            CreditsAnswer::NotMetered => Err(Unavailability::NoLimitsReported),
        }
    }

    // HelmcodeTests.cookies
    #[test]
    fn cookie_headers() {
        let cloud = site("cloud").expect("cloud");
        let nan = site("nanBuilders").expect("nan");
        let cloud_url = "https://cloud-api.helmcode.com/api/usage/credits";
        let nan_url = "https://cloud-api.nan.builders/api/usage/credits";
        assert_eq!(
            cookie_header(
                "Cookie: _ga=1; __Host-session=abc; theme=dark",
                cloud,
                cloud_url
            )
            .as_deref(),
            Some("__Host-session=abc")
        );
        assert_eq!(
            cookie_header("_ga=1; sid=abc; theme=dark", nan, nan_url).as_deref(),
            Some("sid=abc; theme=dark")
        );
        match &META.credential {
            Credential::SessionCookie { host, cookies } => {
                assert_eq!(*host, "cloud-api.helmcode.com");
                assert_eq!(*cookies, &["__Host-session"]);
            }
            _ => panic!("Helmcode reads a browser session"),
        }
    }

    // HelmcodeTests.scopedSession
    #[test]
    fn scoped_imported_session() {
        let saved = serde_json::json!({
            "pulseSession": 1,
            "browser": "chrome",
            "cookies": [
                {"name": "session", "value": "credits", "domain": "nan.builders", "hostOnly": false, "path": "/", "secure": true},
                {"name": "dash", "value": "1", "domain": "cloud.nan.builders", "hostOnly": true, "path": "/", "secure": true},
                {"name": "api", "value": "2", "domain": "cloud-api.nan.builders", "hostOnly": true, "path": "/api/usage", "secure": true},
                {"name": "_ga", "value": "3", "domain": "nan.builders", "hostOnly": false, "path": "/", "secure": false}
            ]
        })
        .to_string();
        let nan = site("nanBuilders").expect("nan");
        assert_eq!(
            cookie_header(
                &saved,
                nan,
                "https://cloud-api.nan.builders/api/usage/credits"
            )
            .as_deref(),
            Some("api=2; session=credits")
        );
        assert_eq!(
            cookie_header(&saved, nan, "https://cloud-api.nan.builders/api/billing").as_deref(),
            Some("session=credits")
        );
    }

    // HelmcodeTests.missingSession
    #[test]
    fn invalid_header_is_not_sent() {
        let cloud = site("cloud").expect("cloud");
        let url = "https://cloud-api.helmcode.com/api/usage/credits";
        assert_eq!(
            cookie_header("Cookie: __Host-session=a\nX-Injected: 1", cloud, url),
            None
        );
        assert_eq!(cookie_header("theme=dark", cloud, url), None);
    }

    // HelmcodeTests.noAllowance
    #[test]
    fn zero_allowance_is_no_limits() {
        assert_eq!(
            credits(r#"{"enabled":true,"allowanceCredits":0,"usedCredits":0}"#).err(),
            Some(Unavailability::NoLimitsReported)
        );
    }

    // HelmcodeTests.unreadableCredits
    #[test]
    fn unreadable_credit_replies() {
        for json in [
            r#"{"enabled":"yes"}"#,
            r#"{"enabled":true,"usedCredits":1}"#,
            r#"{"enabled":true,"allowanceCredits":-5,"usedCredits":1}"#,
            "<html>",
            "[]",
        ] {
            assert!(matches!(
                credits_read(json.as_bytes()),
                CreditsAnswer::Unreadable
            ));
        }
    }

    // HelmcodeTests.spent
    #[test]
    fn spent_needs_no_remainder_and_no_pack() {
        let spent = credits(
            r#"{"enabled":true,"allowanceCredits":100,"usedCredits":100,"remainingCredits":0}"#,
        )
        .unwrap_or_else(|_| {
            ProviderUsage::unavailable(
                AccountKey::primary(ProviderId::Helmcode),
                Unavailability::UnreadableReply,
            )
        });
        assert!(spent.windows[0].is_exhausted);
        let pack = credits(
            r#"{"enabled":true,"allowanceCredits":100,"usedCredits":100,"remainingCredits":0,"packCredits":5}"#,
        )
        .unwrap_or_else(|_| ProviderUsage::unavailable(AccountKey::primary(ProviderId::Helmcode), Unavailability::UnreadableReply));
        assert!(!pack.windows[0].is_exhausted);
        let silent = credits(r#"{"enabled":true,"allowanceCredits":100,"usedCredits":100}"#)
            .unwrap_or_else(|_| {
                ProviderUsage::unavailable(
                    AccountKey::primary(ProviderId::Helmcode),
                    Unavailability::UnreadableReply,
                )
            });
        assert!(!silent.windows[0].is_exhausted);
        assert!(!silent.windows[0].reports_length);
        assert_eq!(silent.windows[0].resets_at, None);
    }

    // HelmcodeTests.credits
    #[test]
    fn credit_period_reading() {
        let usage = credits(CREDITS).unwrap_or_else(|_| {
            ProviderUsage::unavailable(
                AccountKey::primary(ProviderId::Helmcode),
                Unavailability::UnreadableReply,
            )
        });
        let window = &usage.windows[0];
        assert_eq!(window.id, "helmcode.credits");
        assert_eq!(window.kind, Kind::Credits);
        assert!((window.used_fraction - 1750.5 / 7000.0).abs() < 1e-12);
        assert_eq!(window.resets_at, profile_date(Some("2026-12-06T16:01:55Z")));
        assert!(window.reports_length);
        assert_eq!(window.window_seconds, 30 * 86_400);
        assert!(!window.is_exhausted);
        assert!(
            window.amounts
                == Some(Amounts {
                    used: 1750.5,
                    remaining: Some(5249.5),
                    limit: 7000.0,
                    currency: None,
                })
        );
    }

    // HelmcodeTests.tokens and HelmcodeTests.premium
    #[test]
    fn token_caps_and_premium() {
        let usage = quota_reading(
            QUOTA.as_bytes(),
            false,
            AccountKey::primary(ProviderId::Helmcode),
            fixed_now(),
        )
        .unwrap_or_else(|_| {
            ProviderUsage::unavailable(
                AccountKey::primary(ProviderId::Helmcode),
                Unavailability::UnreadableReply,
            )
        });
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|window| window.id.as_str())
                .collect::<Vec<_>>(),
            [
                "helmcode.model.fixture-monthly",
                "helmcode.model.fixture-spent"
            ]
        );
        let monthly = &usage.windows[0];
        assert_eq!(monthly.kind, Kind::Monthly);
        assert_eq!(monthly.scope.as_deref(), Some("fixture-monthly"));
        assert!((monthly.used_fraction - 0.25).abs() < 1e-12);
        assert_eq!(
            monthly.resets_at,
            profile_date(Some("2026-12-01T00:00:00Z"))
        );
        assert!(!monthly.reports_length);
        assert!(!monthly.is_exhausted);
        assert!(usage.windows[1].is_exhausted);

        assert!(is_premium(BILLING.as_bytes()));
        let premium = quota_reading(
            QUOTA.as_bytes(),
            true,
            AccountKey::primary(ProviderId::Helmcode),
            fixed_now(),
        )
        .unwrap_or_else(|_| {
            ProviderUsage::unavailable(
                AccountKey::primary(ProviderId::Helmcode),
                Unavailability::UnreadableReply,
            )
        });
        let rolling = premium
            .windows
            .iter()
            .find(|window| window.id == "helmcode.model.fixture-rolling")
            .expect("rolling");
        assert_eq!(rolling.kind, Kind::Other { seconds: 4 * 3_600 });
        assert_eq!(rolling.window_seconds, 4 * 3_600);
        assert!(rolling.reports_length);
        assert_eq!(rolling.used_fraction, 0.0);
    }
}

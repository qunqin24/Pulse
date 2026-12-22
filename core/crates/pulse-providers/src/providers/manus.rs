use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Request;
use serde_json::{Map, Value};

pub struct Manus;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Manus,
    display_name: "Manus",
    billing: Billing::Subscription,
    icon_resource: "manus",
    credential: Credential::SessionCookie {
        host: "manus.im",
        cookies: &["session_id"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "manus",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://api.manus.im/user.v1.UserService/GetAvailableCredits";
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Safari/537.36";

fn trim_whitespaces(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() && c != '\n' && c != '\r')
}

/// `ProviderProfile.keep` for the one cookie this provider sends.
fn keep(header: &str, names: &[&str]) -> Option<String> {
    let first = *names.first()?;
    let required: Vec<&str> = first.split('|').collect();
    let patterns: Vec<&str> = names.iter().flat_map(|name| name.split('|')).collect();
    let matches = |name: &str, pattern: &str| -> bool {
        if let Some(prefix) = pattern.strip_suffix('*') {
            !prefix.is_empty() && name.starts_with(prefix) && name.len() > prefix.len()
        } else {
            name == pattern
        }
    };
    let mut pairs: Vec<(String, String)> = Vec::new();
    for part in header.split(';') {
        let trimmed = trim_whitespaces(part);
        let Some((name, value)) = trimmed.split_once('=') else {
            continue;
        };
        if !value.is_empty() && patterns.iter().any(|pattern| matches(name, pattern)) {
            pairs.push((name.to_owned(), value.to_owned()));
        }
    }
    if !pairs
        .iter()
        .any(|(name, _)| required.iter().any(|pattern| matches(name, pattern)))
    {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    let kept: Vec<String> = pairs
        .into_iter()
        .filter(|(name, _)| seen.insert(name.clone()))
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    (!kept.is_empty()).then(|| kept.join("; "))
}

/// The `session_id` value out of the kept `name=value` header.
fn session_token(header: &str) -> Option<String> {
    let kept = keep(header, &["session_id"])?;
    let (_, value) = kept.split_once('=')?;
    (!value.is_empty()).then(|| value.to_owned())
}

fn request(token: &str) -> Request {
    let mut request = Request::get(ENDPOINT);
    request.method = "POST".into();
    request.body = Some(b"{}".to_vec());
    request
        .headers
        .insert("Authorization".into(), format!("Bearer {token}"));
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request
        .headers
        .insert("Connect-Protocol-Version".into(), "1".into());
    request
        .headers
        .insert("Origin".into(), "https://manus.im".into());
    request
        .headers
        .insert("Referer".into(), "https://manus.im/".into());
    request
        .headers
        .insert("User-Agent".into(), USER_AGENT.into());
    request
}

fn profile_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|text| !text.is_empty())?;
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

#[derive(Default)]
struct Credits {
    total: Option<f64>,
    periodic: Option<f64>,
    pro_monthly: Option<f64>,
    refresh: Option<f64>,
    max_refresh: Option<f64>,
    next_refresh: Option<String>,
    interval: Option<String>,
}

impl Credits {
    fn from_map(map: &Map<String, Value>) -> Self {
        fn figure(map: &Map<String, Value>, key: &str) -> Option<f64> {
            match map.get(key)? {
                Value::Number(number) => number.as_f64(),
                Value::String(text) => text.parse::<f64>().ok(),
                _ => None,
            }
        }
        fn text(map: &Map<String, Value>, key: &str) -> Option<String> {
            match map.get(key)? {
                Value::String(text) => Some(text.clone()),
                _ => None,
            }
        }
        Self {
            total: figure(map, "totalCredits"),
            periodic: figure(map, "periodicCredits"),
            pro_monthly: figure(map, "proMonthlyCredits"),
            refresh: figure(map, "refreshCredits"),
            max_refresh: figure(map, "maxRefreshCredits"),
            next_refresh: text(map, "nextRefreshTime"),
            interval: text(map, "refreshInterval"),
        }
    }

    fn has_any_figure(&self) -> bool {
        [
            self.total,
            self.periodic,
            self.pro_monthly,
            self.refresh,
            self.max_refresh,
        ]
        .iter()
        .any(Option::is_some)
    }
}

/// The credits object, bare or inside one of the envelopes Manus has used.
fn parse_credits(data: &[u8]) -> Option<Credits> {
    let root = match serde_json::from_slice::<Value>(data).ok()? {
        Value::Object(map) => map,
        _ => return None,
    };
    let mut envelope_ok = true;
    let mut fields: Vec<Credits> = Vec::new();
    for key in ["data", "result", "response", "availableCredits"] {
        match root.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::Object(map)) => fields.push(Credits::from_map(map)),
            Some(_) => envelope_ok = false,
        }
    }
    let bare = Credits::from_map(&root);
    if envelope_ok {
        if let Some(found) = fields.into_iter().find(Credits::has_any_figure) {
            return Some(found);
        }
    }
    bare.has_any_figure().then_some(bare)
}

fn window(
    id: &str,
    kind: Kind,
    size: Option<f64>,
    left: Option<f64>,
    seconds: i64,
    reports_length: bool,
    resets_at: Option<Instant>,
) -> Option<UsageWindow> {
    let size = size.filter(|size| size.is_finite() && *size > 0.0)?;
    let left = left.filter(|left| left.is_finite() && *left >= 0.0)?;
    let fraction = (size - left).max(0.0) / size;
    let mut window = UsageWindow::new(id, kind, fraction, seconds, resets_at);
    window.reports_length = reports_length;
    window.is_exhausted = left <= 0.0;
    Some(window)
}

fn reading(
    data: &[u8],
    account: AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    let credits = parse_credits(data).ok_or(Unavailability::UnreadableReply)?;
    let mut windows = Vec::new();
    let daily = credits
        .interval
        .as_deref()
        .is_some_and(|interval| interval.to_lowercase().contains("daily"));
    if let Some(window) = window(
        "manus.refresh",
        if daily { Kind::Daily } else { Kind::Credits },
        credits.max_refresh,
        credits.refresh,
        86_400,
        daily,
        profile_date(credits.next_refresh.as_deref()),
    ) {
        windows.push(window);
    }
    if let Some(window) = window(
        "manus.monthly",
        Kind::Monthly,
        credits.pro_monthly,
        credits.periodic,
        30 * 86_400,
        false,
        None,
    ) {
        windows.push(window);
    }
    let total = credits
        .total
        .filter(|total| total.is_finite() && *total >= 0.0);
    if windows.is_empty() && total.is_none() {
        return Err(Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    if total.is_some() {
        usage.has_balance = true;
    }
    Ok(usage)
}

#[async_trait]
impl UsageProvider for Manus {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(token) = ctx.trimmed_credential().and_then(session_token) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let reply = match ctx.env.http.send(request(&token)).await {
            Ok(reply) => reply,
            Err(_) => return ProviderUsage::unavailable(ctx.account, Unavailability::Unreachable),
        };
        match profile_http::classify(reply, Unavailability::SessionExpired) {
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
            Ok(body) => {
                let result = reading(&body, ctx.account.clone(), ctx.env.clock.now());
                result.unwrap_or_else(|reason| ProviderUsage::unavailable(ctx.account, reason))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREDITS: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/manus-credits.json");

    fn fixed_now() -> Instant {
        DateTime::parse_from_rfc3339("2026-12-20T08:00:00.000Z")
            .map(|date| date.with_timezone(&Utc))
            .unwrap_or_default()
    }

    fn usage(data: &str) -> ProviderUsage {
        let account = AccountKey::primary(ProviderId::Manus);
        let result = reading(data.as_bytes(), account.clone(), fixed_now());
        result.unwrap_or_else(|reason| ProviderUsage::unavailable(account, reason))
    }

    // ManusTests.credits
    #[test]
    fn credits_reading() {
        let usage = usage(CREDITS);
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == AccountKey::primary(ProviderId::Manus));
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [Kind::Daily, Kind::Monthly]
        );
        let fractions: Vec<f64> = usage.windows.iter().map(|w| w.used_fraction).collect();
        assert!((fractions[0] - 0.75).abs() < 1e-12);
        assert!((fractions[1] - 0.7).abs() < 1e-12);
        assert!(usage.windows[0].reports_length);
        assert_eq!(
            usage.windows[0].resets_at,
            profile_date(Some("2026-04-13T00:00:00Z"))
        );
        assert!(!usage.windows[1].reports_length);
        assert_eq!(usage.windows[1].resets_at, None);
        assert!(usage.credit_remaining.is_none());
        assert!(usage.has_balance);
    }

    // ManusTests.envelope
    #[test]
    fn envelope_reading() {
        let usage = usage(r#"{"data":{"proMonthlyCredits":100,"periodicCredits":40}}"#);
        assert_eq!(usage.windows.len(), 1);
        assert!((usage.windows[0].used_fraction - 0.6).abs() < 1e-12);
        assert!(!usage.has_balance);
    }

    // ManusTests.sparse
    #[test]
    fn sparse_figures_left_off() {
        let usage = usage(
            r#"{"totalCredits":"1200","periodicCredits":"300","proMonthlyCredits":1000,
             "refreshCredits":"bad","maxRefreshCredits":100,"nextRefreshTime":0,"refreshInterval":"DAILY REFRESH"}"#,
        );
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [Kind::Monthly]
        );
        assert!((usage.windows[0].used_fraction - 0.7).abs() < 1e-12);
    }

    // ManusTests.otherInterval
    #[test]
    fn interval_not_daily_claims_no_length() {
        let usage =
            usage(r#"{"refreshCredits":1,"maxRefreshCredits":4,"refreshInterval":"weekly"}"#);
        assert_eq!(usage.windows[0].kind, Kind::Credits);
        assert!(!usage.windows[0].reports_length);
    }

    // ManusTests.totalOnly
    #[test]
    fn total_only_is_balance() {
        let usage = usage(r#"{"totalCredits":5}"#);
        assert_eq!(usage.state, State::Live);
        assert!(usage.windows.is_empty());
        assert!(usage.has_balance);
    }

    // ManusTests.unreadable
    #[test]
    fn unreadable_replies() {
        for json in [
            r#"{"nextRefreshTime":"2026-04-13T00:00:00Z","refreshInterval":"daily"}"#,
            r#"{"code":"unauthenticated","message":"expired"}"#,
            "[]",
            "not json",
        ] {
            assert_eq!(
                usage(json).state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // ManusTests.token
    #[test]
    fn session_token_values() {
        assert_eq!(
            session_token("session_id=abc; other=x").as_deref(),
            Some("abc")
        );
        assert_eq!(
            session_token("other=x; session_id=a=b").as_deref(),
            Some("a=b")
        );
    }

    // ManusTests.missingSession
    #[test]
    fn without_session_there_is_none() {
        assert_eq!(session_token("other=x"), None);
    }

    // ManusTests.refused
    #[test]
    fn refused_is_expired() {
        let reply = pulse_platform::Response {
            status: 401,
            headers: Default::default(),
            body: Vec::new(),
        };
        assert_eq!(
            profile_http::classify(reply, Unavailability::SessionExpired),
            Err(Unavailability::SessionExpired)
        );
    }
}

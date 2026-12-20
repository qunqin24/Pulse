use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;
use serde_json::Value;

pub struct GrokBot;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::GrokBot,
    display_name: "Grok Bot",
    billing: Billing::Subscription,
    icon_resource: "xai",
    credential: Credential::LocalLogin,
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::PulseSignIn,
        UsageSource::SavedLogin,
    ],
    sites: &[],
    setup_slug: "grok-bot",
    discovery_paths: &["/Applications/Grok Bot.app", "Applications/Grok Bot.app"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://cursor.com/api/dashboard/get-sand-usage-status";
const EXPIRY_HEADROOM: f64 = 60.0;

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if bytes.is_empty() || bytes.len() % 4 != 0 {
        return None;
    }
    let chunks = bytes.len() / 4;
    let mut out = vec![];
    for (index, chunk) in bytes.chunks(4).enumerate() {
        let &[a, b, c, d] = chunk else {
            return None;
        };
        let last = index + 1 == chunks;
        let a = base64_value(a)?;
        let b = base64_value(b)?;
        if c == b'=' && d == b'=' {
            if !last {
                return None;
            }
            out.push((a << 2) | (b >> 4));
        } else if d == b'=' {
            if !last {
                return None;
            }
            let c = base64_value(c)?;
            out.push((a << 2) | (b >> 4));
            out.push((b << 4) | (c >> 2));
        } else {
            let c = base64_value(c)?;
            let d = base64_value(d)?;
            out.push((a << 2) | (b >> 4));
            out.push((b << 4) | (c >> 2));
            out.push((c << 6) | d);
        }
    }
    Some(out)
}

fn json_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        _ => None,
    }
}

fn session_cookie(token: &str, now: Instant) -> Option<String> {
    let parts: Vec<&str> = token.split('.').filter(|part| !part.is_empty()).collect();
    if parts.len() != 3 {
        return None;
    }
    let raw = *parts.get(1)?;
    let mut encoded = raw.replace('-', "+").replace('_', "/");
    let padding = (4 - encoded.chars().count() % 4) % 4;
    encoded.push_str(&"=".repeat(padding));
    let data = decode_base64(&encoded)?;
    let claims = match serde_json::from_slice::<Value>(&data).ok()? {
        Value::Object(map) => map,
        _ => return None,
    };
    let subject = claims.get("sub")?.as_str()?;
    let expiry = claims.get("exp").and_then(json_number)?;
    let now_seconds =
        now.timestamp() as f64 + f64::from(now.timestamp_subsec_nanos()) / 1_000_000_000.0;
    let remaining = expiry - now_seconds;
    if remaining.is_nan() || remaining <= EXPIRY_HEADROOM {
        return None;
    }
    let account = subject.split('|').filter(|part| !part.is_empty()).last()?;
    if account.is_empty() {
        return None;
    }
    Some(format!("WorkosCursorSessionToken={account}%3A%3A{token}"))
}

fn build_request(cookie: &str) -> Request {
    let mut request = Request::get(ENDPOINT);
    request.method = "POST".into();
    request.headers.insert("Cookie".into(), cookie.into());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    request
        .headers
        .insert("Origin".into(), "https://cursor.com".into());
    request.body = Some(b"{}".to_vec());
    request
}

fn parse_date(text: &str) -> Option<Instant> {
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

#[derive(Deserialize)]
struct Reply {
    #[serde(rename = "currentPeriodStart")]
    current_period_start: Option<String>,
    #[serde(rename = "nextResetTimestampUtc")]
    next_reset_timestamp_utc: Option<String>,
    #[serde(rename = "usagePercent")]
    usage_percent: Option<f64>,
    #[serde(rename = "hasNonZeroIncludedLimit")]
    has_non_zero_included_limit: Option<bool>,
    #[serde(rename = "includedLimitZero")]
    included_limit_zero: Option<bool>,
    #[serde(rename = "usesPooledEnterpriseAllowance")]
    uses_pooled_enterprise_allowance: Option<bool>,
    #[serde(rename = "grokPlanLabel")]
    grok_plan_label: Option<String>,
}

fn measured_seconds(start: Option<Instant>, end: Option<Instant>) -> Option<i64> {
    let start = start?;
    let end = end?;
    let seconds = (end - start).as_seconds_f64();
    if !seconds.is_finite() || !(518_400.0..=691_200.0).contains(&seconds) {
        return None;
    }
    Some(seconds.round() as i64)
}

fn window(reply: &Reply) -> Option<UsageWindow> {
    if reply.uses_pooled_enterprise_allowance == Some(true)
        || reply.included_limit_zero == Some(true)
        || reply.has_non_zero_included_limit != Some(true)
    {
        return None;
    }
    let percent = reply.usage_percent?;
    let start = reply.current_period_start.as_deref().and_then(parse_date);
    let end = reply
        .next_reset_timestamp_utc
        .as_deref()
        .and_then(parse_date);
    let span = measured_seconds(start, end);
    let used = (percent / 100.0).clamp(0.0, 1.0);
    let mut window = UsageWindow::new(
        "grokBot",
        Kind::Weekly,
        used,
        span.unwrap_or(7 * 86_400),
        end,
    );
    window.reports_length = span.is_some();
    window.is_exhausted = percent >= 100.0;
    Some(window)
}

fn absence(reply: &Reply) -> Unavailability {
    let said_something = reply.uses_pooled_enterprise_allowance.is_some()
        || reply.included_limit_zero.is_some()
        || reply.has_non_zero_included_limit.is_some();
    if !said_something {
        return Unavailability::UnreadableReply;
    }
    let entitled = reply.uses_pooled_enterprise_allowance != Some(true)
        && reply.included_limit_zero != Some(true)
        && reply.has_non_zero_included_limit == Some(true);
    if entitled {
        Unavailability::NoLimitsReported
    } else {
        Unavailability::GrokBotNotIncluded
    }
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(body) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(window) = window(&reply) else {
        return unavailable(account, absence(&reply));
    };
    let plan = reply
        .grok_plan_label
        .as_deref()
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_owned);
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = vec![window];
    usage.plan = plan;
    usage
}

#[async_trait]
impl UsageProvider for GrokBot {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx
            .credential
            .as_deref()
            .and_then(|token| session_cookie(token, ctx.env.clock.now()))
        else {
            return unavailable(ctx.account, Unavailability::SignedOut);
        };
        let request = build_request(&cookie);
        let reply = match ctx.env.http.send(request).await {
            Ok(reply) => reply,
            Err(_) => return unavailable(ctx.account, Unavailability::Unreachable),
        };
        match reply.status {
            200 => reading(&reply.body, ctx.account, ctx.env.clock.now()),
            401 | 403 => unavailable(ctx.account, Unavailability::SignedOut),
            429 => unavailable(ctx.account, Unavailability::RateLimited),
            _ => unavailable(ctx.account, Unavailability::ServerError),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, json};

    fn fixed_now() -> Instant {
        DateTime::from_timestamp(1_779_264_000, 0).unwrap_or_default()
    }

    fn reply(value: Value) -> Reply {
        serde_json::from_value(value).unwrap_or(Reply {
            current_period_start: None,
            next_reset_timestamp_utc: None,
            usage_percent: None,
            has_non_zero_included_limit: None,
            included_limit_zero: None,
            uses_pooled_enterprise_allowance: None,
            grok_plan_label: None,
        })
    }

    fn included(extra: Value) -> Reply {
        let mut fields = Map::new();
        fields.insert("usagePercent".into(), json!(30));
        fields.insert("hasNonZeroIncludedLimit".into(), json!(true));
        fields.insert("includedLimitZero".into(), json!(false));
        fields.insert("usesPooledEnterpriseAllowance".into(), json!(false));
        if let Some(extra) = extra.as_object() {
            for (key, value) in extra {
                fields.insert(key.clone(), value.clone());
            }
        }
        reply(Value::Object(fields))
    }

    // GrokBotParsingTests.normalReplyBecomesOneWeeklyWindow
    #[test]
    fn normal_reply_becomes_one_weekly_window() {
        let reply = reply(json!({
            "currentPeriodStart": "2026-01-01T00:00:00Z",
            "nextResetTimestampUtc": "2026-01-08T00:00:00Z",
            "usagePercent": 30,
            "hasNonZeroIncludedLimit": true,
            "includedLimitZero": false,
            "usesPooledEnterpriseAllowance": false,
            "grokPlanLabel": "Grok Bot Plan"
        }));
        let window = window(&reply).expect("window");
        assert_eq!(window.id, "grokBot");
        assert_eq!(window.kind, Kind::Weekly);
        assert!((window.used_fraction - 0.30).abs() < 0.000_001);
        assert_eq!(window.window_seconds, 7 * 86_400);
        assert_eq!(window.resets_at, DateTime::from_timestamp(1_767_830_400, 0));
        assert!(window.reports_length);
        assert!(!window.is_exhausted);
    }

    // GrokBotParsingTests.noStatedResetMeansNoResetLine
    #[test]
    fn no_stated_reset_means_no_reset_line() {
        let reply = reply(json!({
            "currentPeriodStart": "2026-01-01T00:00:00Z",
            "usagePercent": 55,
            "hasNonZeroIncludedLimit": true,
            "includedLimitZero": false,
            "usesPooledEnterpriseAllowance": false,
            "grokPlanLabel": "Grok Bot Plan"
        }));
        let window = window(&reply).expect("window");
        assert_eq!(window.resets_at, None);
        assert!(!window.reports_length);
    }

    // GrokBotParsingTests.absentPercentageProducesNoWindowEvenWhenIncluded
    #[test]
    fn absent_percentage_produces_no_window_even_when_included() {
        let reply = reply(json!({
            "currentPeriodStart": "2026-01-01T00:00:00Z",
            "hasNonZeroIncludedLimit": true,
            "includedLimitZero": false,
            "usesPooledEnterpriseAllowance": false
        }));
        assert!(window(&reply).is_none());
    }

    // GrokBotParsingTests.excludedPlanDrawsNoWindowDespiteZeroPercent
    #[test]
    fn excluded_plan_draws_no_window_despite_zero_percent() {
        let reply = reply(json!({
            "currentPeriodStart": "2026-01-01T00:00:00Z",
            "usagePercent": 0,
            "hasNonZeroIncludedLimit": false,
            "includedLimitZero": true,
            "usesPooledEnterpriseAllowance": false,
            "upgradeRecommendation": "Upgrade to Pro+ for $500 of Grok Bot usage each week",
            "grokPlanLabel": "Grok Bot Plan"
        }));
        assert!(window(&reply).is_none());
    }

    // GrokBotParsingTests.excludedIsReportedAsNotIncluded
    #[test]
    fn excluded_is_reported_as_not_included() {
        let reply = reply(json!({
            "currentPeriodStart": "2026-01-01T00:00:00Z",
            "usagePercent": 0,
            "hasNonZeroIncludedLimit": false,
            "includedLimitZero": true,
            "usesPooledEnterpriseAllowance": false
        }));
        assert_eq!(absence(&reply), Unavailability::GrokBotNotIncluded);
    }

    // GrokBotParsingTests.pooledEnterpriseAllowanceIsNotIncluded
    #[test]
    fn pooled_enterprise_allowance_is_not_included() {
        let reply = reply(json!({
            "usagePercent": 0,
            "usesPooledEnterpriseAllowance": true,
            "hasNonZeroIncludedLimit": true
        }));
        assert!(window(&reply).is_none());
        assert_eq!(absence(&reply), Unavailability::GrokBotNotIncluded);
    }

    // GrokBotParsingTests.replySayingNothingIsUnreadable
    #[test]
    fn reply_saying_nothing_is_unreadable() {
        let reply = reply(json!({
            "sandTrialExpiresAt": "2026-02-01T00:00:00Z",
            "sandTrialCancelable": true
        }));
        assert!(window(&reply).is_none());
        assert_eq!(absence(&reply), Unavailability::UnreadableReply);
    }

    // GrokBotParsingTests.usagePercentOf100MarksExhausted
    #[test]
    fn usage_percent_of_100_marks_exhausted() {
        let reply = reply(json!({
            "currentPeriodStart": "2026-01-01T00:00:00Z",
            "nextResetTimestampUtc": "2026-01-08T00:00:00Z",
            "usagePercent": 100,
            "hasNonZeroIncludedLimit": true,
            "includedLimitZero": false,
            "usesPooledEnterpriseAllowance": false
        }));
        let window = window(&reply).expect("window");
        assert_eq!(window.used_fraction, 1.0);
        assert!(window.is_exhausted);
    }

    // GrokBotParsingTests.bothStampsGiveTheLength
    #[test]
    fn both_stamps_give_the_length() {
        let reply = reply(json!({
            "currentPeriodStart": "2026-01-01T12:00:00Z",
            "nextResetTimestampUtc": "2026-01-08T00:00:00Z",
            "usagePercent": 30,
            "hasNonZeroIncludedLimit": true,
            "includedLimitZero": false,
            "usesPooledEnterpriseAllowance": false
        }));
        let window = window(&reply).expect("window");
        assert_eq!(window.window_seconds, 6 * 86_400 + 12 * 3_600);
        assert!(window.reports_length);
        let halfway = DateTime::from_timestamp(1_767_830_400 - 3 * 86_400 - 6 * 3_600, 0);
        let elapsed = halfway
            .and_then(|now| window.elapsed_fraction(now))
            .unwrap_or(0.0);
        assert!((elapsed - 0.5).abs() < 0.000_001);
    }

    // GrokBotParsingTests.oneStampIsNoLength
    #[test]
    fn one_stamp_is_no_length() {
        let reset_only = window(&included(json!({
            "currentPeriodStart": null,
            "nextResetTimestampUtc": "2026-01-08T00:00:00Z"
        })))
        .expect("reset only");
        assert_eq!(reset_only.window_seconds, 7 * 86_400);
        assert!(!reset_only.reports_length);
        assert!(reset_only.resets_at.is_some());
        let sample = DateTime::from_timestamp(1_767_600_000, 0);
        assert_eq!(
            sample.and_then(|now| reset_only.elapsed_fraction(now)),
            None
        );

        let start_only = window(&included(json!({
            "currentPeriodStart": "2026-01-01T00:00:00Z",
            "nextResetTimestampUtc": null
        })))
        .expect("start only");
        assert!(!start_only.reports_length);
        assert_eq!(start_only.resets_at, None);

        let backwards = window(&included(json!({
            "currentPeriodStart": "2026-01-08T00:00:00Z",
            "nextResetTimestampUtc": "2026-01-01T00:00:00Z"
        })))
        .expect("backwards");
        assert!(!backwards.reports_length);

        let month = window(&included(json!({
            "currentPeriodStart": "2025-12-08T00:00:00Z",
            "nextResetTimestampUtc": "2026-01-08T00:00:00Z"
        })))
        .expect("month");
        assert!(!month.reports_length);
        assert_eq!(month.window_seconds, 7 * 86_400);
    }

    fn base64url(text: &str) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes = text.as_bytes();
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let mut values = [0u8; 3];
            for (index, byte) in chunk.iter().enumerate() {
                if let Some(slot) = values.get_mut(index) {
                    *slot = *byte;
                }
            }
            let combined = ((u32::from(values[0])) << 16)
                | ((u32::from(values[1])) << 8)
                | u32::from(values[2]);
            let indexes = [
                (combined >> 18) & 63,
                (combined >> 12) & 63,
                (combined >> 6) & 63,
                combined & 63,
            ];
            let take = match chunk.len() {
                1 => 2,
                2 => 3,
                _ => 4,
            };
            for index in indexes.iter().take(take) {
                if let Some(byte) = TABLE.get(*index as usize) {
                    out.push(char::from(*byte));
                }
            }
        }
        out.replace('+', "-").replace('/', "_")
    }

    fn jwt(expiry: i64) -> String {
        let header = base64url(r#"{"alg":"none"}"#);
        let payload = base64url(&format!(r#"{{"sub":"auth0|user_test","exp":{expiry}}}"#));
        format!("{header}.{payload}.sig")
    }

    #[test]
    fn session_cookie_reads_claims_and_expiry() {
        let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap_or_default();
        let token = jwt(4_102_444_800);
        let cookie = session_cookie(&token, now).expect("cookie");
        assert!(cookie.starts_with("WorkosCursorSessionToken=user_test%3A%3A"));
        let expired = jwt(1);
        assert_eq!(session_cookie(&expired, now), None);
        assert_eq!(session_cookie("not-a-jwt", now), None);
    }

    #[test]
    fn request_is_the_dashboard_cookie_call() {
        let request = build_request("WorkosCursorSessionToken=user%3A%3Atoken");
        assert_eq!(request.method, "POST");
        assert_eq!(request.url, ENDPOINT);
        assert_eq!(request.header("Accept"), Some("application/json"));
        assert_eq!(request.header("Content-Type"), Some("application/json"));
        assert_eq!(request.header("Origin"), Some("https://cursor.com"));
        assert_eq!(request.body.as_deref(), Some(&b"{}"[..]));
    }

    #[test]
    fn empty_object_is_unreadable() {
        let usage = reading(b"{}", AccountKey::primary(ProviderId::GrokBot), fixed_now());
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::UnreadableReply
            }
        );
        assert!(META.spending_is_watched_locally);
    }
}

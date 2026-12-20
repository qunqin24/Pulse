use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;

pub struct KimiCode;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::KimiCode,
    display_name: "Kimi Code",
    billing: Billing::Subscription,
    icon_resource: "kimi",
    credential: Credential::ApiKey { optional: false },
    brand_colour: Some(0x7AA5FF),
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "kimi-code",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[derive(Deserialize)]
struct Reply {
    user: Option<User>,
    usage: Option<Detail>,
    usages: Option<Usages>,
    limits: Option<Vec<Limit>>,
}
#[derive(Deserialize)]
struct User {
    membership: Option<Membership>,
}
#[derive(Deserialize)]
struct Membership {
    level: Option<String>,
}
#[derive(Deserialize)]
struct Detail {
    limit: Option<String>,
    used: Option<String>,
    remaining: Option<String>,
    #[serde(rename = "resetTime")]
    reset_time: Option<String>,
}
#[derive(Deserialize)]
struct Window {
    duration: Option<i64>,
    #[serde(rename = "timeUnit")]
    time_unit: Option<String>,
}
#[derive(Deserialize)]
struct Limit {
    window: Option<Window>,
    detail: Option<Detail>,
}
#[derive(Deserialize)]
struct Ratio {
    #[serde(rename = "used_ratio")]
    used_ratio: Option<f64>,
    #[serde(rename = "reset_time")]
    reset_time: Option<String>,
}
#[derive(Deserialize)]
struct Usages {
    #[serde(rename = "limit_month_code")]
    month_code: Option<Ratio>,
    #[serde(rename = "limit_month_total")]
    month_total: Option<Ratio>,
}

#[async_trait]
impl UsageProvider for KimiCode {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        use Unavailability::*;
        // Swift checks the raw string's emptiness rather than trimming it.
        let Some(key) = ctx.credential.as_deref().filter(|key| !key.is_empty()) else {
            return ProviderUsage::unavailable(ctx.account, ApiKeyMissing);
        };
        let mut request = Request::get("https://api.kimi.com/coding/v1/usages");
        request
            .headers
            .insert("Authorization".into(), format!("Bearer {key}"));
        let reply = match ctx.env.http.send(request).await {
            Ok(reply) => reply,
            Err(_) => return ProviderUsage::unavailable(ctx.account, Unreachable),
        };
        // Only 200 is a reading; every other status, redirects included, is a server error.
        match reply.status {
            200 => {}
            401 | 403 => return ProviderUsage::unavailable(ctx.account, ApiKeyRefused),
            429 => return ProviderUsage::unavailable(ctx.account, RateLimited),
            _ => return ProviderUsage::unavailable(ctx.account, ServerError),
        }
        let reply: Reply = match serde_json::from_slice(&reply.body) {
            Ok(reply) => reply,
            Err(_) => return ProviderUsage::unavailable(ctx.account, UnreadableReply),
        };
        let windows = parse_windows(&reply);
        if windows.is_empty() {
            return ProviderUsage::unavailable(ctx.account, NoLimitsReported);
        }
        let mut usage = ProviderUsage::new(ctx.account, State::Live, Some(ctx.env.clock.now()));
        usage.windows = windows;
        usage.plan = reply
            .user
            .as_ref()
            .and_then(|user| user.membership.as_ref())
            .and_then(|membership| plan_name(membership.level.as_deref()));
        usage
    }
}

fn number(text: Option<&str>) -> Option<f64> {
    text?.parse::<f64>().ok()
}
fn date(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}
// Swift's max/min propagate a NaN argument; f64::max/min would discard it.
fn swift_max(x: f64, y: f64) -> f64 {
    if y >= x { y } else { x }
}
fn swift_min(x: f64, y: f64) -> f64 {
    if y < x { y } else { x }
}
fn duration(window: Option<&Window>) -> Option<i64> {
    let window = window?;
    let count = window.duration?;
    if count <= 0 {
        return None;
    }
    let unit = match window.time_unit.as_deref() {
        Some("TIME_UNIT_SECOND") => 1,
        Some("TIME_UNIT_MINUTE") => 60,
        Some("TIME_UNIT_HOUR") => 3_600,
        Some("TIME_UNIT_DAY") => 86_400,
        _ => return None,
    };
    UsageWindow::length(count, unit)
}
fn kind_for(seconds: i64) -> Kind {
    match seconds {
        18_000 => Kind::FiveHour,
        604_800 => Kind::Weekly,
        2_592_000 => Kind::Monthly,
        _ => Kind::Other { seconds },
    }
}
fn window(
    detail: Option<&Detail>,
    id: String,
    kind: Kind,
    seconds: i64,
    reports_length: bool,
) -> Option<UsageWindow> {
    let detail = detail?;
    let limit = number(detail.limit.as_deref())?;
    if limit.is_nan() || limit <= 0.0 {
        return None;
    }
    let used = match number(detail.used.as_deref()) {
        Some(used) => used,
        None => limit - number(detail.remaining.as_deref())?,
    };
    let fraction = swift_min(swift_max(used / limit, 0.0), 1.0);
    let mut window = UsageWindow::new(
        id,
        kind,
        fraction,
        seconds,
        detail.reset_time.as_deref().and_then(date),
    );
    window.reports_length = reports_length;
    window.is_exhausted = used >= limit;
    Some(window)
}
fn monthly(ratio: Option<&Ratio>, id: &str, scope: &str) -> Option<UsageWindow> {
    let ratio = ratio?;
    let used = ratio.used_ratio?;
    if !used.is_finite() {
        return None;
    }
    let fraction = swift_min(swift_max(used, 0.0), 1.0);
    let mut window = UsageWindow::new(
        id,
        Kind::Monthly,
        fraction,
        30 * 86_400,
        ratio.reset_time.as_deref().and_then(date),
    );
    window.scope = Some(scope.into());
    window.reports_length = false;
    window.is_exhausted = used >= 1.0;
    Some(window)
}
fn parse_windows(reply: &Reply) -> Vec<UsageWindow> {
    let mut found = vec![];
    if let Some(limits) = &reply.limits {
        for (index, limit) in limits.iter().enumerate() {
            let Some(seconds) = duration(limit.window.as_ref()) else {
                continue;
            };
            if let Some(window) = window(
                limit.detail.as_ref(),
                format!("limit.{index}.{seconds}"),
                kind_for(seconds),
                seconds,
                true,
            ) {
                found.push(window);
            }
        }
    }
    if let Some(weekly) = window(
        reply.usage.as_ref(),
        "weekly".into(),
        Kind::Weekly,
        604_800,
        false,
    ) {
        found.push(weekly);
    }
    if let Some(code) = monthly(
        reply
            .usages
            .as_ref()
            .and_then(|usages| usages.month_code.as_ref()),
        "month.code",
        "Code",
    ) {
        found.push(code);
    }
    if let Some(total) = monthly(
        reply
            .usages
            .as_ref()
            .and_then(|usages| usages.month_total.as_ref()),
        "month.total",
        "Total",
    ) {
        found.push(total);
    }
    // Stable sort keeps equal-length rows in the order the reply listed them.
    found.sort_by_key(|window| window.window_seconds);
    found
}
fn plan_name(level: Option<&str>) -> Option<String> {
    let level = level?;
    if level.is_empty() {
        return None;
    }
    let bare = level.strip_prefix("LEVEL_").unwrap_or(level);
    let words: Vec<String> = bare
        .split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            let first = chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>())
                .unwrap_or_default();
            format!("{first}{}", chars.as_str().to_lowercase())
        })
        .collect();
    Some(words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(json: &str) -> Option<Reply> {
        serde_json::from_str(json).ok()
    }

    // KimiCodeParsingTests.planNameMapping
    #[test]
    fn plan_names() {
        assert_eq!(
            plan_name(Some("LEVEL_INTERMEDIATE")),
            Some("Intermediate".into())
        );
        assert_eq!(
            plan_name(Some("LEVEL_ADVANCED_PLUS")),
            Some("Advanced Plus".into())
        );
        assert_eq!(plan_name(Some("mystery")), Some("Mystery".into()));
        assert_eq!(plan_name(Some("")), None);
        assert_eq!(plan_name(None), None);
    }

    // KimiCodeParsingTests.normalReply, unrecognisedTimeUnitIsDropped, countsAreStrings
    #[test]
    fn normal_reply() {
        let reply: Reply = serde_json::from_str(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/kimi-code-normal.json"
        ))
        .unwrap();
        let windows = parse_windows(&reply);
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            ["limit.0.18000", "weekly", "limit.1.2592000"]
        );
        assert_eq!(
            windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [Kind::FiveHour, Kind::Weekly, Kind::Monthly]
        );
        assert!((windows[0].used_fraction - 0.4).abs() < 0.000_001);
        assert!(windows[0].reports_length);
        assert_eq!(windows[0].resets_at, date("2026-09-26T18:00:00Z"));
        assert!((windows[1].used_fraction - 0.25).abs() < 0.000_001);
        assert!(!windows[1].reports_length);
        assert_eq!(windows[1].resets_at, date("2026-10-01T00:00:00Z"));
        assert!((windows[2].used_fraction - 0.7).abs() < 0.000_001);
        assert!(windows[2].reports_length);
        assert_eq!(
            plan_name(
                reply
                    .user
                    .as_ref()
                    .and_then(|u| u.membership.as_ref())
                    .and_then(|m| m.level.as_deref())
            ),
            Some("Intermediate".into())
        );
        assert_eq!(
            reply.usage.as_ref().and_then(|u| u.used.as_deref()),
            Some("250")
        );
    }

    // KimiCodeParsingTests.monthlyUsages
    #[test]
    fn monthly_usages() {
        let mut reply: Reply = serde_json::from_str(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/kimi-code-monthly.json"
        ))
        .unwrap();
        let windows = parse_windows(&reply);
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            ["limit.0.18000", "month.code", "month.total"]
        );
        assert_eq!(
            windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [Kind::FiveHour, Kind::Monthly, Kind::Monthly]
        );
        assert_eq!(
            windows
                .iter()
                .map(|w| w.scope.as_deref())
                .collect::<Vec<_>>(),
            [None, Some("Code"), Some("Total")]
        );
        assert!((windows[0].used_fraction - 0.28).abs() < 0.000_001);
        assert!((windows[1].used_fraction - 0.7023).abs() < 0.000_001);
        assert!((windows[2].used_fraction - 0.7723).abs() < 0.000_001);
        assert!(
            windows[1..]
                .iter()
                .all(|w| !w.reports_length && w.window_seconds == 30 * 86_400)
        );
        assert_eq!(windows[1].resets_at, date("2026-11-20T00:00:00Z"));
        // limit_5h repeats limits[0] and is not read a second time.
        reply.usages.as_mut().unwrap().month_code = None;
        assert_eq!(parse_windows(&reply).len(), 2);
    }

    // KimiCodeParsingTests.monthlyEdges
    #[test]
    fn monthly_edges() {
        let reply = decode(
            r#"{"usages": {"limit_month_code": {"reset_time": "2026-11-20T00:00:00Z"},
                    "limit_month_total": {"used_ratio": 1.0}}}"#,
        )
        .unwrap();
        let windows = parse_windows(&reply);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, "month.total");
        assert!(windows[0].is_exhausted);
        assert_eq!(windows[0].resets_at, None);
    }

    // KimiCodeParsingTests.minutesAndSecondsConvert, unnamedWindowLengthIsKept,
    // nonPositiveDurationIsDropped, DurationOverflowTests.kimi
    #[test]
    fn durations() {
        let reply = decode(
            r#"{"limits":[
              {"window":{"duration":90,"timeUnit":"TIME_UNIT_SECOND"},"detail":{"limit":"10","used":"5"}},
              {"window":{"duration":3,"timeUnit":"TIME_UNIT_MINUTE"},"detail":{"limit":"10","used":"5"}}
            ]}"#,
        )
        .unwrap();
        let windows = parse_windows(&reply);
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            ["limit.0.90", "limit.1.180"]
        );
        assert_eq!(
            windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [Kind::Other { seconds: 90 }, Kind::Other { seconds: 180 }]
        );
        let reply = decode(
            r#"{"limits":[{"window":{"duration":3,"timeUnit":"TIME_UNIT_HOUR"},"detail":{"limit":"10","used":"5"}}]}"#,
        )
        .unwrap();
        assert_eq!(
            parse_windows(&reply)
                .iter()
                .map(|w| w.kind)
                .collect::<Vec<_>>(),
            [Kind::Other { seconds: 3 * 3_600 }]
        );
        let reply = decode(
            r#"{"limits":[
              {"window":{"duration":0,"timeUnit":"TIME_UNIT_HOUR"},"detail":{"limit":"10","used":"5"}},
              {"window":{"duration":-5,"timeUnit":"TIME_UNIT_DAY"},"detail":{"limit":"10","used":"5"}}
            ]}"#,
        )
        .unwrap();
        assert!(parse_windows(&reply).is_empty());
        let json = r#"{"limits":[
          {"window":{"duration":9223372036854775807,"timeUnit":"TIME_UNIT_DAY"},
           "detail":{"limit":"10","used":"1","resetTime":"2026-10-01T00:00:00.000Z"}},
          {"window":{"duration":5,"timeUnit":"TIME_UNIT_HOUR"},
           "detail":{"limit":"10","used":"1","resetTime":"2026-10-01T00:00:00.000Z"}}
        ]}"#;
        let reply = decode(json).unwrap();
        let seconds: Vec<_> = parse_windows(&reply)
            .iter()
            .map(|w| w.window_seconds)
            .collect();
        assert_eq!(seconds, [18_000]);
    }

    // KimiCodeParsingTests.missingFieldsDrawNothing, exhaustedWeeklyAllowance,
    // garbageReplyFailsToDecode
    #[test]
    fn missing_exhausted_and_garbage() {
        let reply: Reply = serde_json::from_str(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/kimi-code-missing-fields.json"
        ))
        .unwrap();
        assert!(parse_windows(&reply).is_empty());
        assert_eq!(
            plan_name(
                reply
                    .user
                    .as_ref()
                    .and_then(|u| u.membership.as_ref())
                    .and_then(|m| m.level.as_deref())
            ),
            None
        );
        let reply: Reply = serde_json::from_str(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/kimi-code-exhausted.json"
        ))
        .unwrap();
        let windows = parse_windows(&reply);
        let weekly = windows.iter().find(|w| w.id == "weekly").unwrap();
        assert_eq!(weekly.used_fraction, 1.0);
        assert!(weekly.is_exhausted);
        assert_eq!(plan_name(Some("LEVEL_ADVANCED")), Some("Advanced".into()));
        assert!(decode("not json at all").is_none());
    }
}

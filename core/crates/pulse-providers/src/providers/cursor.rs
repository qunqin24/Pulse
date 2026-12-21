use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Amounts, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use pulse_platform::{Request, Response};
use serde::Deserialize;
use serde_json::Value;

pub struct Cursor;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Cursor,
    display_name: "Grok Build",
    billing: Billing::Subscription,
    icon_resource: "cursor",
    credential: Credential::LocalLogin,
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "cursor",
    discovery_paths: &["Library/Application Support/Cursor/User/globalStorage/state.vscdb"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const USAGE_SUMMARY: &str = "https://cursor.com/api/usage-summary";
const PLAN_INFO: &str = "https://cursor.com/api/dashboard/get-plan-info";
const PERIOD_USAGE: &str = "https://cursor.com/api/dashboard/get-current-period-usage";
const EXPIRY_HEADROOM: f64 = 60.0;

fn now_seconds(now: Instant) -> f64 {
    now.timestamp() as f64 + f64::from(now.timestamp_subsec_nanos()) / 1_000_000_000.0
}

fn parse_date(text: &str) -> Option<Instant> {
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn json_number(value: Option<&Value>) -> Option<f64> {
    value.and_then(number)
}

fn instant_from_millis(milliseconds: f64) -> Option<Instant> {
    if !milliseconds.is_finite() || milliseconds <= 0.0 {
        return None;
    }
    let seconds = milliseconds / 1000.0;
    let whole = seconds.floor();
    let mut secs = whole as i64;
    let mut nanos = ((seconds - whole) * 1_000_000_000.0).round() as i64;
    if nanos >= 1_000_000_000 {
        secs += 1;
        nanos -= 1_000_000_000;
    }
    if nanos < 0 {
        secs -= 1;
        nanos += 1_000_000_000;
    }
    DateTime::from_timestamp(secs, nanos as u32)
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
    let data = STANDARD.decode(encoded.as_bytes()).ok()?;
    let claims = match serde_json::from_slice::<Value>(&data).ok()? {
        Value::Object(map) => map,
        _ => return None,
    };
    let subject = claims.get("sub")?.as_str()?;
    let expiry = json_number(claims.get("exp"))?;
    if expiry - now_seconds(now) <= EXPIRY_HEADROOM {
        return None;
    }
    let account = subject
        .split('|')
        .filter(|part| !part.is_empty())
        .last()?;
    if account.is_empty() {
        return None;
    }
    Some(format!(
        "WorkosCursorSessionToken={account}%3A%3A{token}"
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reply {
    #[serde(default)]
    billing_cycle_start: Option<String>,
    #[serde(default)]
    billing_cycle_end: Option<String>,
    #[serde(default)]
    membership_type: Option<String>,
    #[serde(default)]
    individual_usage: Option<Individual>,
    #[serde(default)]
    team_usage: Option<Team>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Individual {
    #[serde(default)]
    plan: Option<Allowance>,
    #[serde(default)]
    on_demand: Option<Allowance>,
    #[serde(default)]
    overall: Option<Allowance>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Team {
    #[serde(default)]
    pooled: Option<Allowance>,
    #[serde(default)]
    on_demand: Option<Allowance>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Allowance {
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    used: Option<f64>,
    #[serde(default)]
    limit: Option<f64>,
    #[serde(default)]
    remaining: Option<f64>,
    #[serde(default)]
    auto_percent_used: Option<f64>,
    #[serde(default)]
    api_percent_used: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PeriodUsageReply {
    #[serde(default)]
    plan_usage: Option<PlanUsage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanUsage {
    #[serde(default)]
    total_percent_used: Option<f64>,
}

struct PlanInfo {
    is_weekly: bool,
    resets_at: Option<Instant>,
}

fn parse_period(value: &Value) -> Result<bool, ()> {
    match value {
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Ok(integer == 2)
            } else if let Some(float) = number.as_f64() {
                if float.is_finite()
                    && float.fract() == 0.0
                    && float >= i64::MIN as f64
                    && float <= i64::MAX as f64
                {
                    Ok(float as i64 == 2)
                } else {
                    Err(())
                }
            } else {
                Err(())
            }
        }
        Value::String(text) => {
            let name = text.to_uppercase();
            Ok(name == "INCLUDED_USAGE_PERIOD_WEEKLY" || name == "WEEKLY")
        }
        _ => Err(()),
    }
}

fn parse_stamp(value: &Value) -> Option<Instant> {
    let milliseconds = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => {
            let trimmed = text.trim_matches(|c: char| {
                c.is_whitespace()
                    && !matches!(
                        c,
                        '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
                    )
            });
            match trimmed.parse::<f64>() {
                Ok(parsed) if parsed.is_finite() => Some(parsed),
                _ => None,
            }
        }
        _ => None,
    }?;
    instant_from_millis(milliseconds)
}

fn parse_plan_info_reply(data: &[u8]) -> Result<Option<PlanInfo>, ()> {
    let value: Value = serde_json::from_slice(data).map_err(|_| ())?;
    let root = value.as_object().ok_or(())?;
    let Some(plan_value) = root.get("planInfo") else {
        return Ok(None);
    };
    if plan_value.is_null() {
        return Ok(None);
    }
    let plan = plan_value.as_object().ok_or(())?;
    let is_weekly = match plan.get("includedUsagePeriod") {
        None | Some(Value::Null) => false,
        Some(value) => parse_period(value)?,
    };
    let resets_at = plan.get("includedUsageResetsAt").and_then(parse_stamp);
    Ok(Some(PlanInfo {
        is_weekly,
        resets_at,
    }))
}

fn cycle_seconds(start: Option<Instant>, end: Option<Instant>) -> Option<i64> {
    let (start, end) = (start?, end?);
    let seconds = (end.timestamp() - start.timestamp()) as f64
        + f64::from(end.timestamp_subsec_nanos()) / 1_000_000_000.0
        - f64::from(start.timestamp_subsec_nanos()) / 1_000_000_000.0;
    if !seconds.is_finite() || seconds < 1.0 {
        return None;
    }
    Some(seconds.round() as i64)
}

fn pool(
    percent: Option<f64>,
    id: &str,
    scope: &str,
    resets: Option<Instant>,
    length: Option<i64>,
) -> Option<UsageWindow> {
    let percent = percent?;
    let mut window = UsageWindow::new(
        id,
        Kind::Monthly,
        (percent / 100.0).clamp(0.0, 1.0),
        length.unwrap_or(30 * 86_400),
        resets,
    );
    window.scope = Some(scope.into());
    window.reports_length = length.is_some();
    window.is_exhausted = percent >= 100.0;
    Some(window)
}

fn money(
    allowance: Option<&Allowance>,
    id: &str,
    kind: Kind,
    resets: Option<Instant>,
    length: Option<i64>,
) -> Option<UsageWindow> {
    let allowance = allowance?;
    if allowance.enabled == Some(false) {
        return None;
    }
    let used = allowance.used?;
    let limit = allowance.limit.filter(|limit| *limit > 0.0)?;
    let mut window = UsageWindow::new(
        id,
        kind,
        (used / limit).clamp(0.0, 1.0),
        length.unwrap_or(30 * 86_400),
        resets,
    );
    window.reports_length = length.is_some();
    window.is_exhausted = used >= limit;
    window.amounts = Some(Amounts {
        used: used / 100.0,
        remaining: allowance.remaining.map(|remaining| remaining / 100.0),
        limit: limit / 100.0,
        currency: Some("USD".into()),
    });
    Some(window)
}

fn windows(reply: &Reply) -> Vec<UsageWindow> {
    let resets = reply.billing_cycle_end.as_deref().and_then(parse_date);
    let length = cycle_seconds(
        reply.billing_cycle_start.as_deref().and_then(parse_date),
        resets,
    );
    let plan = reply
        .individual_usage
        .as_ref()
        .and_then(|usage| usage.plan.as_ref())
        .or_else(|| {
            reply
                .team_usage
                .as_ref()
                .and_then(|usage| usage.pooled.as_ref())
        });
    let overall = reply
        .individual_usage
        .as_ref()
        .and_then(|usage| usage.overall.as_ref());
    let mut found = Vec::new();
    if let Some(window) = pool(
        plan.and_then(|plan| plan.auto_percent_used),
        "cursorModels",
        "Grok Build Models",
        resets,
        length,
    ) {
        found.push(window);
    }
    if let Some(window) = pool(
        plan.and_then(|plan| plan.api_percent_used),
        "otherModels",
        "Other Models",
        resets,
        length,
    ) {
        found.push(window);
    }
    if found.is_empty() {
        if let Some(window) = money(
            plan.or(overall),
            "plan",
            Kind::Monthly,
            resets,
            length,
        ) {
            found.push(window);
        }
    }
    let on_demand = reply
        .individual_usage
        .as_ref()
        .and_then(|usage| usage.on_demand.as_ref())
        .or_else(|| {
            reply
                .team_usage
                .as_ref()
                .and_then(|usage| usage.on_demand.as_ref())
        });
    if let Some(window) = money(on_demand, "onDemand", Kind::Spend, resets, length) {
        found.push(window);
    }
    found
}

fn weekly_windows(
    plan: &PlanInfo,
    usage: &PeriodUsageReply,
    summary: Vec<UsageWindow>,
) -> Vec<UsageWindow> {
    let mut found = Vec::new();
    if let Some(percent) = usage
        .plan_usage
        .as_ref()
        .and_then(|usage| usage.total_percent_used)
        .filter(|percent| percent.is_finite())
    {
        let mut window = UsageWindow::new(
            "weekly",
            Kind::Weekly,
            (percent / 100.0).clamp(0.0, 1.0),
            7 * 86_400,
            plan.resets_at,
        );
        window.is_exhausted = percent >= 100.0;
        found.push(window);
    }
    found.extend(summary.into_iter().filter(|window| window.kind == Kind::Spend));
    found
}

fn remaining_allowance(reply: &Reply) -> Option<&Allowance> {
    reply
        .individual_usage
        .as_ref()
        .and_then(|usage| usage.plan.as_ref())
        .or_else(|| {
            reply
                .team_usage
                .as_ref()
                .and_then(|usage| usage.pooled.as_ref())
        })
        .or_else(|| {
            reply
                .individual_usage
                .as_ref()
                .and_then(|usage| usage.overall.as_ref())
        })
}

fn remaining(reply: &Reply) -> Option<f64> {
    remaining_allowance(reply).and_then(|allowance| allowance.remaining)
}

fn plan_name(membership: Option<&str>) -> Option<String> {
    let membership = membership.filter(|name| !name.is_empty())?;
    let mut name = String::new();
    for part in membership.split('_').filter(|part| !part.is_empty()) {
        let mapped = if part == "plus" {
            "+".to_owned()
        } else {
            let mut chars = part.chars();
            let mut text = String::new();
            if let Some(first) = chars.next() {
                text.extend(first.to_uppercase());
                text.push_str(&chars.as_str().to_lowercase());
            }
            text
        };
        if name.is_empty() || mapped == "+" {
            name.push_str(&mapped);
        } else {
            name.push(' ');
            name.push_str(&mapped);
        }
    }
    Some(name)
}

fn base_request(url: &str, cookie: &str) -> Request {
    let mut request = Request::get(url);
    request.headers.insert("Cookie".into(), cookie.into());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request
}

fn post_request(url: &str, cookie: &str) -> Request {
    let mut request = base_request(url, cookie);
    request.method = "POST".into();
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    request
        .headers
        .insert("Origin".into(), "https://cursor.com".into());
    request.body = Some(b"{}".to_vec());
    request
}

fn status_reason(status: u16) -> Option<Unavailability> {
    match status {
        200 => None,
        401 | 403 => Some(Unavailability::CursorLoginExpired),
        429 => Some(Unavailability::RateLimited),
        _ => Some(Unavailability::ServerError),
    }
}

async fn read_value<T: for<'de> Deserialize<'de>>(
    ctx: &FetchContext<'_>,
    request: Request,
) -> Result<T, Unavailability> {
    let reply: Response = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(_) => return Err(Unavailability::Unreachable),
    };
    if let Some(reason) = status_reason(reply.status) {
        return Err(reason);
    }
    serde_json::from_slice(&reply.body).map_err(|_| Unavailability::UnreadableReply)
}

fn unavailable(reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(AccountKey::primary(ProviderId::Cursor), reason)
}

#[async_trait]
impl UsageProvider for Cursor {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(token) = ctx.credential.as_deref() else {
            return unavailable(Unavailability::CursorSignInRequired);
        };
        let now = ctx.env.clock.now();
        let Some(cookie) = session_cookie(token, now) else {
            return unavailable(Unavailability::CursorLoginExpired);
        };
        let reply: Reply = match read_value(&ctx, base_request(USAGE_SUMMARY, &cookie)).await {
            Ok(reply) => reply,
            Err(reason) => return unavailable(reason),
        };
        let mut found = windows(&reply);

        let plan_reply: Result<Option<PlanInfo>, Unavailability> =
            match ctx.env.http.send(post_request(PLAN_INFO, &cookie)).await {
                Ok(response) => {
                    if let Some(_reason) = status_reason(response.status) {
                        Err(Unavailability::CursorLoginExpired)
                    } else {
                        parse_plan_info_reply(&response.body).map_err(|_| Unavailability::UnreadableReply)
                    }
                }
                Err(_) => Err(Unavailability::Unreachable),
            };
        if let Ok(Some(plan)) = plan_reply {
            if plan.is_weekly {
                let usage: PeriodUsageReply = match read_value(
                    &ctx,
                    post_request(PERIOD_USAGE, &cookie),
                )
                .await
                {
                    Ok(usage) => usage,
                    Err(reason) => return unavailable(reason),
                };
                found = weekly_windows(&plan, &usage, found);
            }
        }
        if found.is_empty() {
            return unavailable(Unavailability::NoLimitsReported);
        }
        let mut usage = ProviderUsage::new(
            AccountKey::primary(ProviderId::Cursor),
            State::Live,
            Some(now),
        );
        usage.windows = found;
        usage.plan = plan_name(reply.membership_type.as_deref());
        usage.has_balance = remaining(&reply).is_some();
        usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/cursor-normal.json");
    const ONDEMAND: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/cursor-ondemand.json");
    const TEAM: &str = include_str!("../../../../../Tests/PulseTests/Fixtures/cursor-team.json");
    const MISSING: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/cursor-missing-fields.json");
    const EXHAUSTED: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/cursor-exhausted.json");
    const FALLBACK: &str = include_str!(
        "../../../../../Tests/PulseTests/Fixtures/cursor-fallback-no-pools.json"
    );
    const ENTERPRISE: &str = include_str!(
        "../../../../../Tests/PulseTests/Fixtures/cursor-enterprise-overall.json"
    );
    const PLAN_WEEKLY: &str = include_str!(
        "../../../../../Tests/PulseTests/Fixtures/cursor-plan-info-weekly.json"
    );
    const PLAN_MONTHLY: &str = include_str!(
        "../../../../../Tests/PulseTests/Fixtures/cursor-plan-info-monthly.json"
    );
    const PERIOD_WEEKLY: &str = include_str!(
        "../../../../../Tests/PulseTests/Fixtures/cursor-period-usage-weekly.json"
    );
    const PERIOD_NO_FIGURE: &str = include_str!(
        "../../../../../Tests/PulseTests/Fixtures/cursor-period-usage-no-figure.json"
    );

    fn reply(text: &str) -> Reply {
        serde_json::from_str(text).expect("reply")
    }

    fn plan_info(text: &str) -> PlanInfo {
        parse_plan_info_reply(text.as_bytes())
            .expect("parse")
            .expect("plan info")
    }

    fn period(text: &str) -> PeriodUsageReply {
        serde_json::from_str(text).expect("period")
    }

    // CursorParsingTests.normalReply
    #[test]
    fn normal_reply() {
        let reply = reply(NORMAL);
        let windows = windows(&reply);
        let ids: Vec<_> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["cursorModels", "otherModels"]);
        assert!(windows.iter().all(|w| w.kind == Kind::Monthly));
        let scopes: Vec<_> = windows.iter().map(|w| w.scope.as_deref()).collect();
        assert_eq!(scopes, [Some("Grok Build Models"), Some("Other Models")]);
        let reset = parse_date("2026-10-01T00:00:00.000Z");
        assert!(windows.iter().all(|w| w.resets_at == reset));
        assert!(windows.iter().all(|w| !w.reports_length && !w.is_exhausted));
        assert_eq!(
            plan_name(reply.membership_type.as_deref()).as_deref(),
            Some("Pro+")
        );
        assert_eq!(remaining(&reply).map(|cents| cents / 100.0), Some(8.0));
    }

    // CursorParsingTests.percentagesAreNotFractions
    #[test]
    fn percentages_are_not_fractions() {
        let windows = windows(&reply(NORMAL));
        assert!((windows[0].used_fraction - 0.000267).abs() < 0.000_000_1);
        assert!((windows[1].used_fraction - 0.0005).abs() < 0.000_000_1);
        assert_eq!(windows[0].percent_value(false), 1);
    }

    // CursorParsingTests.onDemandIsAThirdWindowWhenEnabled
    #[test]
    fn on_demand_is_a_third_window_when_enabled() {
        let windows = windows(&reply(ONDEMAND));
        let ids: Vec<_> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["cursorModels", "otherModels", "onDemand"]);
        let last = windows.last().expect("last");
        assert_eq!(last.kind, Kind::Spend);
        assert!((last.used_fraction - 0.35).abs() < 0.000_001);
        assert!(!last.is_exhausted);
    }

    // CursorParsingTests.onDemandOffIsNotAWindow
    #[test]
    fn on_demand_off_is_not_a_window() {
        let windows = windows(&reply(NORMAL));
        assert!(!windows.iter().any(|w| w.id == "onDemand"));
    }

    // CursorParsingTests.fallbackWhenNoPoolsReported
    #[test]
    fn fallback_when_no_pools_reported() {
        let windows = windows(&reply(FALLBACK));
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, "plan");
        assert_eq!(windows[0].kind, Kind::Monthly);
        assert!((windows[0].used_fraction - 0.25).abs() < 0.000_001);
        assert!(!windows[0].reports_length);
    }

    // CursorParsingTests.teamAccountSubstitution
    #[test]
    fn team_account_substitution() {
        let reply = reply(TEAM);
        let windows = windows(&reply);
        let ids: Vec<_> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["cursorModels", "otherModels", "onDemand"]);
        assert!((windows[0].used_fraction - 0.15).abs() < 0.000_001);
        assert!((windows[1].used_fraction - 0.03).abs() < 0.000_001);
        assert!((windows[2].used_fraction - 0.2).abs() < 0.000_001);
        assert_eq!(remaining(&reply).map(|cents| cents / 100.0), Some(70.0));
    }

    // CursorParsingTests.missingFieldsDrawNothing
    #[test]
    fn missing_fields_draw_nothing() {
        let reply = reply(MISSING);
        assert!(windows(&reply).is_empty());
        assert_eq!(plan_name(reply.membership_type.as_deref()), None);
        assert_eq!(remaining(&reply), None);
    }

    // CursorParsingTests.exhaustedPool
    #[test]
    fn exhausted_pool() {
        let windows = windows(&reply(EXHAUSTED));
        assert_eq!(windows[0].used_fraction, 1.0);
        assert!(windows[0].is_exhausted);
        assert_eq!(windows[1].used_fraction, 0.0);
        assert!(!windows[1].is_exhausted);
    }

    // CursorParsingTests.planNameMapping
    #[test]
    fn plan_name_mapping() {
        assert_eq!(plan_name(Some("pro_plus")).as_deref(), Some("Pro+"));
        assert_eq!(plan_name(Some("free")).as_deref(), Some("Free"));
        assert_eq!(
            plan_name(Some("mystery_tier")).as_deref(),
            Some("Mystery Tier")
        );
        assert_eq!(plan_name(Some("")), None);
        assert_eq!(plan_name(None), None);
    }

    // CursorParsingTests.weeklyPlanReplacesThePools
    #[test]
    fn weekly_plan_replaces_the_pools() {
        let plan = plan_info(PLAN_WEEKLY);
        assert!(plan.is_weekly);
        let summary = windows(&reply(ONDEMAND));
        let windows = weekly_windows(&plan, &period(PERIOD_WEEKLY), summary);
        let ids: Vec<_> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["weekly", "onDemand"]);
        let week = &windows[0];
        assert_eq!(week.kind, Kind::Weekly);
        assert!((week.used_fraction - 0.3551462621885157).abs() < 0.000_000_1);
        assert_eq!(
            week.resets_at,
            instant_from_millis(1_792_475_010_907.0)
        );
        assert!(week.reports_length);
        assert!(!week.is_exhausted);
    }

    // CursorParsingTests.monthlyPlanIsNotWeekly
    #[test]
    fn monthly_plan_is_not_weekly() {
        assert!(!plan_info(PLAN_MONTHLY).is_weekly);
    }

    // CursorParsingTests.periodByNumber
    #[test]
    fn period_by_number() {
        let is_weekly = |json: &str| -> bool {
            let text = format!(r#"{{"planInfo":{{"includedUsagePeriod":{json}}}}}"#);
            parse_plan_info_reply(text.as_bytes())
                .expect("parse")
                .expect("plan")
                .is_weekly
        };
        assert!(is_weekly("2"));
        assert!(!is_weekly("1"));
        assert!(!is_weekly(r#""INCLUDED_USAGE_PERIOD_FORTNIGHTLY""#));
    }

    // CursorParsingTests.weeklyPlanWithoutAFigure
    #[test]
    fn weekly_plan_without_a_figure() {
        let windows = weekly_windows(
            &plan_info(PLAN_WEEKLY),
            &period(PERIOD_NO_FIGURE),
            windows(&reply(NORMAL)),
        );
        assert!(windows.is_empty());
    }

    // CursorParsingTests.garbageReplyFailsToDecode
    #[test]
    fn garbage_reply_fails_to_decode() {
        assert!(serde_json::from_slice::<Reply>(b"not json at all").is_err());
    }

    fn summary(start: Option<&str>, end: Option<&str>) -> Reply {
        let mut fields = serde_json::json!({
            "membershipType": "pro",
            "individualUsage": {
                "plan": {"enabled": true, "used": 500, "limit": 2000, "remaining": 1500,
                         "autoPercentUsed": 10, "apiPercentUsed": 2},
                "onDemand": {"enabled": true, "used": 350, "limit": 1000, "remaining": 650}
            }
        });
        if let (Some(object), Some(start)) = (fields.as_object_mut(), start) {
            object.insert("billingCycleStart".into(), Value::String(start.into()));
        }
        if let (Some(object), Some(end)) = (fields.as_object_mut(), end) {
            object.insert("billingCycleEnd".into(), Value::String(end.into()));
        }
        serde_json::from_value(fields).expect("reply")
    }

    // CursorParsingTests.bothEndsGiveTheLength
    #[test]
    fn both_ends_give_the_length() {
        let windows = windows(&summary(
            Some("2026-10-01T00:00:00.000Z"),
            Some("2026-11-01T00:00:00.000Z"),
        ));
        let ids: Vec<_> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["cursorModels", "otherModels", "onDemand"]);
        assert!(windows.iter().all(|w| w.window_seconds == 31 * 86_400));
        assert!(windows.iter().all(|w| w.reports_length));
        let reset = DateTime::from_timestamp(1_793_491_200, 0);
        assert!(windows.iter().all(|w| w.resets_at == reset));
        let ten_days_in = DateTime::from_timestamp(1_793_491_200 - 21 * 86_400, 0);
        let elapsed = ten_days_in
            .and_then(|now| windows[0].elapsed_fraction(now))
            .expect("elapsed");
        assert!((elapsed - 10.0 / 31.0).abs() < 0.000_001);
    }

    // CursorParsingTests.oneEndKeepsTheSortKey
    #[test]
    fn one_end_keeps_the_sort_key() {
        for reply in [
            summary(None, Some("2026-11-01T00:00:00.000Z")),
            summary(Some("2026-10-01T00:00:00.000Z"), None),
            summary(
                Some("2026-11-01T00:00:00.000Z"),
                Some("2026-10-01T00:00:00.000Z"),
            ),
        ] {
            let windows = windows(&reply);
            assert_eq!(windows.len(), 3);
            assert!(windows.iter().all(|w| w.window_seconds == 30 * 86_400));
            assert!(windows.iter().all(|w| !w.reports_length));
            let now = DateTime::from_timestamp(1_793_491_200, 0);
            assert!(windows.iter().all(|w| w.elapsed_fraction(now.unwrap_or_default()).is_none()));
        }
    }

    // CursorParsingTests.moneyFallbackTakesTheLength
    #[test]
    fn money_fallback_takes_the_length() {
        let windows = windows(&reply(ENTERPRISE));
        let plan = windows
            .iter()
            .find(|w| w.id == "plan")
            .expect("plan window");
        assert_eq!(plan.window_seconds, 31 * 86_400);
        assert!(plan.reports_length);
    }

    // CursorEnterpriseOverallTests.enterpriseOverall
    #[test]
    fn enterprise_overall() {
        let reply = reply(ENTERPRISE);
        let windows = windows(&reply);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, "plan");
        assert_eq!(windows[0].kind, Kind::Monthly);
        assert_eq!(windows[0].used_fraction, 0.001);
        let amounts = windows[0].amounts.as_ref().expect("amounts");
        assert_eq!(amounts.used, 0.8);
        assert_eq!(amounts.limit, 800.0);
        assert_eq!(amounts.remaining, Some(799.2));
        assert_eq!(amounts.currency.as_deref(), Some("USD"));
        assert_eq!(remaining(&reply).map(|cents| cents / 100.0), Some(799.2));
    }

    // CursorAppLoginTests.session(from:)
    #[test]
    fn session_cookie_reads_jwt() {
        let header = "eyJhbGciOiJub25lIn0";
        let payload = "eyJzdWIiOiJhdXRoMHx1c2VyX3Rlc3QiLCJleHAiOjQxMDI0NDQ4MDB9";
        let token = format!("{header}.{payload}.sig");
        let now = DateTime::from_timestamp(1_700_000_000, 0).expect("now");
        let cookie = session_cookie(&token, now).expect("cookie");
        assert!(cookie.starts_with("WorkosCursorSessionToken=user_test%3A%3A"));
        assert_eq!(session_cookie("not-a-jwt", now), None);
        let expired = format!(
            "{header}.eyJzdWIiOiJhdXRoMHx1c2VyX3Rlc3QiLCJleHAiOjF9.sig"
        );
        assert_eq!(session_cookie(&expired, now), None);
    }
}

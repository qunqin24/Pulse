use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Request;
use serde_json::{Map, Value};

pub struct AlibabaCodingPlan;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::AlibabaCodingPlan,
    display_name: "Alibaba Coding Plan",
    billing: Billing::Subscription,
    icon_resource: "alibabacloud",
    brand_colour: Some(0xFF6A00),
    credential: Credential::ApiKey { optional: false },
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "alibaba-coding-plan",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

struct Site {
    origin: &'static str,
    region_id: &'static str,
    commodity_code: &'static str,
    page: &'static str,
}
const INTERNATIONAL: Site = Site {
    origin: "https://modelstudio.console.alibabacloud.com",
    region_id: "ap-southeast-1",
    commodity_code: "sfm_codingplan_public_intl",
    page: "https://modelstudio.console.alibabacloud.com/ap-southeast-1/?tab=coding-plan#/efm/coding_plan",
};
const CHINA_MAINLAND: Site = Site {
    origin: "https://bailian.console.aliyun.com",
    region_id: "cn-beijing",
    commodity_code: "sfm_codingplan_public_cn",
    page: "https://bailian.console.aliyun.com/cn-beijing/?tab=model#/efm/coding_plan",
};

#[derive(PartialEq)]
enum Answer {
    Usage(Box<ProviderUsage>),
    AskOtherSite(Unavailability),
    Final(Unavailability),
}

fn trimmed_whitespace(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c == '\t'
            || (c.is_whitespace()
                && !matches!(
                    c,
                    '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
                ))
    })
}
fn iso_date(text: &str) -> Option<Instant> {
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}
fn from_epoch_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let micros = (seconds * 1_000_000.0).round();
    if !micros.is_finite() || micros < i64::MIN as f64 || micros > i64::MAX as f64 {
        return None;
    }
    DateTime::from_timestamp_micros(micros as i64)
}
fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite()),
        Value::String(s) => trimmed_whitespace(s)
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite()),
        _ => None,
    }
}
fn string(value: Option<&Value>) -> Option<String> {
    let Value::String(text) = value? else {
        return None;
    };
    let trimmed = text.trim_matches(char::is_whitespace);
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}
fn date(value: Option<&Value>) -> Option<Instant> {
    if let Some(epoch) = number(value).filter(|n| *n > 0.0) {
        let seconds = if epoch >= 1_000_000_000_000.0 {
            epoch / 1_000.0
        } else {
            epoch
        };
        return from_epoch_seconds(seconds);
    }
    let text = string(value)?;
    if let Some(parsed) = iso_date(&text) {
        return Some(parsed);
    }
    for format in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(&text, format) {
            return Some(naive.and_utc());
        }
    }
    if let Ok(day) = NaiveDate::parse_from_str(&text, "%Y-%m-%d") {
        return day.and_hms_opt(0, 0, 0).map(|naive| naive.and_utc());
    }
    None
}

fn expanded(value: Value) -> Value {
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                if let Ok(inner) = serde_json::from_str::<Value>(trimmed) {
                    return expanded(inner);
                }
            }
            Value::String(text)
        }
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, nested)| (key, expanded(nested)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(expanded).collect()),
        other => other,
    }
}
fn first_object_where<'a>(
    value: &'a Value,
    into_arrays: bool,
    predicate: &impl Fn(&Map<String, Value>) -> bool,
) -> Option<&'a Map<String, Value>> {
    match value {
        Value::Object(object) => {
            if predicate(object) {
                return Some(object);
            }
            for nested in object.values() {
                if let Some(found) = first_object_where(nested, into_arrays, predicate) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) if into_arrays => {
            for nested in items {
                if let Some(found) = first_object_where(nested, into_arrays, predicate) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}
fn first_object_where_map<'a>(
    object: &'a Map<String, Value>,
    into_arrays: bool,
    predicate: &impl Fn(&Map<String, Value>) -> bool,
) -> Option<&'a Map<String, Value>> {
    if predicate(object) {
        return Some(object);
    }
    for nested in object.values() {
        if let Some(found) = first_object_where(nested, into_arrays, predicate) {
            return Some(found);
        }
    }
    None
}
fn first_value<'a>(keys: &[&str], value: &'a Value, into_arrays: bool) -> Option<&'a Value> {
    let object = first_object_where(value, into_arrays, &|object| {
        keys.iter().any(|key| object.contains_key(*key))
    })?;
    keys.iter().find_map(|key| object.get(*key))
}
fn first_int(keys: &[&str], value: &Value) -> Option<i64> {
    fn exact_int(number: f64) -> Option<i64> {
        if number.is_finite()
            && number.fract() == 0.0
            && (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&number)
        {
            Some(number as i64)
        } else {
            None
        }
    }
    match value {
        Value::Object(object) => {
            for key in keys {
                if let Some(found) = object
                    .get(*key)
                    .and_then(|value| number(Some(value)))
                    .and_then(exact_int)
                {
                    return Some(found);
                }
            }
            for nested in object.values() {
                if let Some(found) = first_int(keys, nested) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => {
            for nested in items {
                if let Some(found) = first_int(keys, nested) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}
fn first_string(keys: &[&str], value: &Value) -> Option<String> {
    match value {
        Value::Object(object) => {
            for key in keys {
                if let Some(found) = string(object.get(*key)) {
                    return Some(found);
                }
            }
            for nested in object.values() {
                if let Some(found) = first_string(keys, nested) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => {
            for nested in items {
                if let Some(found) = first_string(keys, nested) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn refusal(tree: &Value) -> Option<Answer> {
    let message = first_string(&["statusMessage", "status_msg", "message", "msg"], tree)
        .map(|text| text.to_lowercase())
        .unwrap_or_default();
    if let Some(status) = first_int(&["statusCode", "status_code", "code"], tree) {
        if status != 0 && status != 200 {
            if status == 401
                || status == 403
                || message.contains("api key")
                || message.contains("unauthorized")
            {
                return Some(Answer::AskOtherSite(Unavailability::ApiKeyRefused));
            }
            return Some(Answer::Final(Unavailability::ServerError));
        }
    }
    let code = first_string(&["code", "status", "statusCode"], tree)
        .map(|text| text.to_lowercase())
        .unwrap_or_default();
    if code.contains("login") || message.contains("login") || message.contains("log in") {
        return Some(Answer::Final(Unavailability::ApiKeyRefused));
    }
    None
}

fn quota_key(name: &str) -> bool {
    matches!(
        name,
        "per5HourUsedQuota"
            | "per5HourTotalQuota"
            | "perWeekUsedQuota"
            | "perWeekTotalQuota"
            | "perBillMonthUsedQuota"
            | "perBillMonthTotalQuota"
    )
}
fn has_quota_key(object: &Map<String, Value>) -> bool {
    object.keys().any(|key| quota_key(key))
}
fn first_named<'a>(keys: &[&str], object: &'a Map<String, Value>) -> Option<&'a Value> {
    for key in keys {
        if let Some(found) = object.get(*key) {
            return Some(found);
        }
    }
    for nested in object.values() {
        if let Value::Object(child) = nested {
            if let Some(found) = first_named(keys, child) {
                return Some(found);
            }
        }
    }
    None
}
fn quota_info_in_object(object: &Map<String, Value>) -> Option<&Map<String, Value>> {
    if let Some(Value::Object(named)) =
        first_named(&["codingPlanQuotaInfo", "coding_plan_quota_info"], object)
    {
        return Some(named);
    }
    first_object_where_map(object, true, &has_quota_key)
}

fn activity(instance: &Map<String, Value>, now: Instant) -> i32 {
    let status_value = instance
        .get("status")
        .or_else(|| instance.get("instanceStatus"));
    if let Some(status) = string(status_value).map(|text| text.to_uppercase()) {
        if matches!(status.as_str(), "VALID" | "ACTIVE") {
            return 3;
        }
        if matches!(
            status.as_str(),
            "EXPIRED" | "INVALID" | "INACTIVE" | "DISABLED" | "TERMINATED" | "STOPPED"
        ) {
            return -1;
        }
    }
    let active = instance.get("isActive").or_else(|| instance.get("active"));
    if let Some(Value::Bool(active)) = active {
        return if *active { 3 } else { -1 };
    }
    let end = ["endTime", "periodEndTime", "expireTime", "expirationTime"]
        .iter()
        .find_map(|key| date(instance.get(*key)));
    if end.is_some_and(|end| end > now) {
        1
    } else {
        0
    }
}
fn active_instance<'a>(
    instances: &'a [&'a Map<String, Value>],
    now: Instant,
) -> Option<&'a Map<String, Value>> {
    let mut best: Option<&Map<String, Value>> = None;
    for instance in instances {
        match best {
            None => best = Some(instance),
            Some(current) => {
                if activity(current, now) < activity(instance, now) {
                    best = Some(instance);
                }
            }
        }
    }
    let best = best?;
    if activity(best, now) > 0 {
        Some(best)
    } else {
        instances.first().copied()
    }
}
fn instance_plan_name(instance: &Map<String, Value>) -> Option<String> {
    [
        "planName",
        "plan_name",
        "instanceName",
        "instance_name",
        "packageName",
        "package_name",
    ]
    .iter()
    .find_map(|key| string(instance.get(*key)))
}
fn plan_name(value: &Value) -> Option<String> {
    first_string(
        &["planName", "plan_name", "packageName", "package_name"],
        value,
    )
}

struct Allowance {
    id: &'static str,
    kind: Kind,
    seconds: i64,
    reports_length: bool,
    used: &'static [&'static str],
    total: &'static [&'static str],
    reset: &'static [&'static str],
}
const ALLOWANCES: &[Allowance] = &[
    Allowance {
        id: "fiveHour",
        kind: Kind::FiveHour,
        seconds: 5 * 3600,
        reports_length: true,
        used: &["per5HourUsedQuota", "perFiveHourUsedQuota"],
        total: &["per5HourTotalQuota", "perFiveHourTotalQuota"],
        reset: &[
            "per5HourQuotaNextRefreshTime",
            "perFiveHourQuotaNextRefreshTime",
        ],
    },
    Allowance {
        id: "weekly",
        kind: Kind::Weekly,
        seconds: 7 * 86400,
        reports_length: true,
        used: &["perWeekUsedQuota"],
        total: &["perWeekTotalQuota"],
        reset: &["perWeekQuotaNextRefreshTime"],
    },
    Allowance {
        id: "monthly",
        kind: Kind::Monthly,
        seconds: 30 * 86400,
        reports_length: false,
        used: &["perBillMonthUsedQuota", "perMonthUsedQuota"],
        total: &["perBillMonthTotalQuota", "perMonthTotalQuota"],
        reset: &[
            "perBillMonthQuotaNextRefreshTime",
            "perMonthQuotaNextRefreshTime",
        ],
    },
];
fn first_value_in<'a>(object: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|key| object.get(*key))
}
fn windows(quota: &Map<String, Value>, now: Instant) -> Vec<UsageWindow> {
    let mut windows = vec![];
    for allowance in ALLOWANCES {
        let Some(used) = number(first_value_in(quota, allowance.used)) else {
            continue;
        };
        let Some(total) = number(first_value_in(quota, allowance.total)) else {
            continue;
        };
        if used < 0.0 || total <= 0.0 {
            continue;
        }
        let reset = date(first_value_in(quota, allowance.reset)).filter(|reset| *reset > now);
        let mut window = UsageWindow::new(
            format!("alibabaCodingPlan.{}", allowance.id),
            allowance.kind,
            used / total,
            allowance.seconds,
            reset,
        );
        window.reports_length = allowance.reports_length;
        window.is_exhausted = used >= total;
        windows.push(window);
    }
    windows
}

fn answer(data: &[u8], account: AccountKey, now: Instant) -> Answer {
    let Ok(parsed) = serde_json::from_slice::<Value>(data) else {
        return Answer::Final(Unavailability::UnreadableReply);
    };
    if !matches!(parsed, Value::Object(_) | Value::Array(_)) {
        return Answer::Final(Unavailability::UnreadableReply);
    }
    let tree = expanded(parsed);
    let Value::Object(root) = &tree else {
        return Answer::Final(Unavailability::UnreadableReply);
    };
    if let Some(refusal) = refusal(&tree) {
        return refusal;
    }
    let instances: Option<Vec<&Map<String, Value>>> = match first_value(
        &["codingPlanInstanceInfos", "coding_plan_instance_infos"],
        &tree,
        true,
    ) {
        Some(Value::Array(items)) => Some(
            items
                .iter()
                .filter_map(|item| match item {
                    Value::Object(object) => Some(object),
                    _ => None,
                })
                .collect(),
        ),
        _ => None,
    };
    let chosen = instances
        .as_ref()
        .and_then(|list| active_instance(list, now));
    let chosen_is_active = chosen.is_some_and(|instance| activity(instance, now) > 0);
    let quota = if let Some(own) = chosen.and_then(quota_info_in_object) {
        Some(own)
    } else if instances.as_ref().is_some_and(|list| list.len() > 1) && chosen_is_active {
        None
    } else {
        quota_info_in_object(root)
    };
    let readings = quota.map(|quota| windows(quota, now)).unwrap_or_default();
    if readings.is_empty() {
        if let Some(list) = &instances {
            if list.iter().all(|instance| activity(instance, now) < 0) {
                return Answer::AskOtherSite(Unavailability::NoPlan);
            }
        }
        return Answer::AskOtherSite(Unavailability::NoLimitsReported);
    }
    let plan = chosen
        .and_then(instance_plan_name)
        .or_else(|| plan_name(&tree));
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = readings;
    usage.plan = plan;
    Answer::Usage(Box::new(usage))
}

fn request(site: &Site, key: &str) -> Request {
    let url = format!(
        "{}/data/api.json?action=zeldaEasy.broadscope-bailian.codingPlan.queryCodingPlanInstanceInfoV2&product=broadscope-bailian&api=queryCodingPlanInstanceInfoV2&currentRegionId={}",
        site.origin, site.region_id
    );
    let body = format!(
        "{{\"queryCodingPlanInstanceInfoRequest\":{{\"commodityCode\":\"{}\"}}}}",
        site.commodity_code
    );
    let mut request = Request::get(url);
    request.method = "POST".into();
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request
        .headers
        .insert("Authorization".into(), format!("Bearer {key}"));
    request.headers.insert("x-api-key".into(), key.into());
    request
        .headers
        .insert("X-DashScope-API-Key".into(), key.into());
    request.headers.insert("Origin".into(), site.origin.into());
    request.headers.insert("Referer".into(), site.page.into());
    request.body = Some(body.into_bytes());
    request
}

async fn ask(site: &Site, key: &str, ctx: &FetchContext<'_>) -> Answer {
    match ctx.env.http.send(request(site, key)).await {
        Err(reason) => Answer::Final(reason),
        Ok(reply) => {
            if matches!(reply.status, 401 | 403 | 404) {
                return Answer::AskOtherSite(if reply.status == 404 {
                    Unavailability::ServerError
                } else {
                    Unavailability::ApiKeyRefused
                });
            }
            match profile_http::classify(reply, Unavailability::ApiKeyRefused) {
                Err(reason) => Answer::Final(reason),
                Ok(data) => answer(&data, ctx.account.clone(), ctx.env.clock.now()),
            }
        }
    }
}

#[async_trait]
impl UsageProvider for AlibabaCodingPlan {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let account = ctx.account.clone();
        let first = ask(&INTERNATIONAL, key, &ctx).await;
        let first_reason = match first {
            Answer::Usage(usage) => return *usage,
            Answer::Final(reason) => return ProviderUsage::unavailable(account, reason),
            Answer::AskOtherSite(reason) => reason,
        };
        let second = ask(&CHINA_MAINLAND, key, &ctx).await;
        match second {
            Answer::Usage(usage) => *usage,
            Answer::Final(reason) | Answer::AskOtherSite(reason) => ProviderUsage::unavailable(
                account,
                if reason == Unavailability::ApiKeyRefused {
                    first_reason
                } else {
                    reason
                },
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::AlibabaCodingPlan)
    }
    fn now() -> Instant {
        from_epoch_seconds(1_700_000_000.0).unwrap()
    }
    const FIXTURE: &[u8] = include_bytes!(
        "../../../../../Tests/PulseTests/Fixtures/alibaba-coding-plan-instances.json"
    );

    // AlibabaCodingPlanTests.allowances
    #[test]
    fn allowances() {
        let result = answer(FIXTURE, account(), now());
        assert!(matches!(result, Answer::Usage(_)));
        let Answer::Usage(usage) = result else {
            return;
        };
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == account());
        assert_eq!(usage.plan.as_deref(), Some("Alibaba Coding Plan Pro"));
        let kinds: Vec<Kind> = usage.windows.iter().map(|w| w.kind).collect();
        assert_eq!(kinds, [Kind::FiveHour, Kind::Weekly, Kind::Monthly]);
        let fractions: Vec<f64> = usage.windows.iter().map(|w| w.used_fraction).collect();
        assert_eq!(
            fractions,
            [52.0 / 1_000.0, 800.0 / 5_000.0, 1_200.0 / 20_000.0]
        );
        assert_eq!(
            usage.windows[0].resets_at,
            Some(from_epoch_seconds(1_700_000_300.0).unwrap())
        );
        assert_eq!(
            usage.windows[1].resets_at,
            Some(from_epoch_seconds(1_700_100_000.0).unwrap())
        );
        let reports: Vec<bool> = usage.windows.iter().map(|w| w.reports_length).collect();
        assert_eq!(reports, [true, true, false]);
    }

    // AlibabaCodingPlanTests.wrapped
    #[test]
    fn wrapped() {
        let inner = r#"{"data":{"codingPlanInstanceInfos":[{"planName":"Coding Plan Lite","status":"VALID","codingPlanQuotaInfo":{"per5HourUsedQuota":0,"per5HourTotalQuota":1000,"per5HourQuotaNextRefreshTime":1700000300000}}]},"statusCode":200}"#;
        let wrapped = serde_json::json!({"successResponse": {"body": inner}}).to_string();
        let result = answer(wrapped.as_bytes(), account(), now());
        assert!(matches!(result, Answer::Usage(_)));
        let Answer::Usage(usage) = result else {
            return;
        };
        assert_eq!(usage.plan.as_deref(), Some("Coding Plan Lite"));
        let fractions: Vec<f64> = usage.windows.iter().map(|w| w.used_fraction).collect();
        assert_eq!(fractions, [0.0]);
    }

    // AlibabaCodingPlanTests.staleReset
    #[test]
    fn stale_reset() {
        let result = answer(
            br#"{"codingPlanQuotaInfo":{"per5HourUsedQuota":10,"per5HourTotalQuota":100,"per5HourQuotaNextRefreshTime":1699999000000}}"#,
            account(),
            now(),
        );
        assert!(matches!(result, Answer::Usage(_)));
        let Answer::Usage(usage) = result else {
            return;
        };
        assert_eq!(usage.windows.len(), 1);
        assert_eq!(usage.windows[0].resets_at, None);
    }

    // AlibabaCodingPlanTests.missingFigures
    #[test]
    fn missing_figures() {
        let json = br#"{"codingPlanQuotaInfo":{"per5HourUsedQuota":10,"perWeekUsedQuota":-4,"perWeekTotalQuota":100,"perBillMonthUsedQuota":3,"perBillMonthTotalQuota":0}}"#;
        let result = answer(json, account(), now());
        assert!(result == Answer::AskOtherSite(Unavailability::NoLimitsReported));
    }

    // AlibabaCodingPlanTests.noPlan
    #[test]
    fn no_plan() {
        for json in [
            r#"{"data":{"codingPlanInstanceInfos":[]},"status_code":0}"#,
            r#"{"data":{"codingPlanInstanceInfos":[{"planName":"Old","status":"EXPIRED"}]},"status_code":0}"#,
        ] {
            let result = answer(json.as_bytes(), account(), now());
            assert!(result == Answer::AskOtherSite(Unavailability::NoPlan));
        }
    }

    // AlibabaCodingPlanTests.planWithoutFigures
    #[test]
    fn plan_without_figures() {
        let json = r#"{"data":{"codingPlanInstanceInfos":[{"planName":"Pro","planUsage":"18%"}]},"status_code":0}"#;
        let result = answer(json.as_bytes(), account(), now());
        assert!(result == Answer::AskOtherSite(Unavailability::NoLimitsReported));
    }

    // AlibabaCodingPlanTests.unreadable
    #[test]
    fn unreadable() {
        for json in ["not json", "[]", "\"text\""] {
            let result = answer(json.as_bytes(), account(), now());
            assert!(result == Answer::Final(Unavailability::UnreadableReply));
        }
    }

    // AlibabaCodingPlanTests.consoleOnly
    #[test]
    fn console_only() {
        let json = r#"{"code":"ConsoleNeedLogin","message":"You need to log in.","successResponse":false}"#;
        let result = answer(json.as_bytes(), account(), now());
        assert!(result == Answer::Final(Unavailability::ApiKeyRefused));
    }

    // AlibabaCodingPlanTests.bodyStatus
    #[test]
    fn body_status() {
        for (json, expected) in [
            (
                r#"{"status_code":401,"message":"Unauthorized"}"#,
                Answer::AskOtherSite(Unavailability::ApiKeyRefused),
            ),
            (
                r#"{"statusCode":400,"message":"Invalid API key"}"#,
                Answer::AskOtherSite(Unavailability::ApiKeyRefused),
            ),
            (
                r#"{"status_code":500,"message":"Internal"}"#,
                Answer::Final(Unavailability::ServerError),
            ),
        ] {
            let result = answer(json.as_bytes(), account(), now());
            assert!(result == expected);
        }
    }

    // AlibabaCodingPlanTests.request
    #[test]
    fn request_shape() {
        for site in [&INTERNATIONAL, &CHINA_MAINLAND] {
            let request = request(site, "sk-test");
            let url = Url::parse(&request.url).unwrap();
            assert_eq!(url.host_str(), Url::parse(site.origin).unwrap().host_str());
            assert_eq!(url.path(), "/data/api.json");
            assert_eq!(request.method, "POST");
            assert_eq!(request.header("Authorization"), Some("Bearer sk-test"));
            assert_eq!(request.header("X-DashScope-API-Key"), Some("sk-test"));
            let body: Value = serde_json::from_slice(request.body.as_deref().unwrap()).unwrap();
            assert_eq!(
                body.pointer("/queryCodingPlanInstanceInfoRequest/commodityCode")
                    .and_then(Value::as_str),
                Some(site.commodity_code)
            );
        }
        assert_eq!(
            Url::parse(INTERNATIONAL.origin).unwrap().host_str(),
            Some("modelstudio.console.alibabacloud.com")
        );
        assert_eq!(
            Url::parse(CHINA_MAINLAND.origin).unwrap().host_str(),
            Some("bailian.console.aliyun.com")
        );
    }
}

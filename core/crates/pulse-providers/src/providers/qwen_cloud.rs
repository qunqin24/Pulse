use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::DateTime;
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::{Request, Response};
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::time::Duration;
use url::Url;

pub struct QwenCloud;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::QwenCloud,
    display_name: "Qwen Cloud",
    billing: Billing::Subscription,
    icon_resource: "qwen",
    credential: Credential::SessionCookie {
        host: "qwencloud.com",
        cookies: &[
            "login_qwencloud_ticket|login_aliyunid_ticket|qwen_sso_ticket",
            "login_current_pk",
            "login_aliyunid_pk",
            "login_aliyunid_csrf",
            "csrf",
            "cna",
            "sec_token",
        ],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "qwen-cloud",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ORIGIN: &str = "https://home.qwencloud.com";
const PAGE: &str = "https://home.qwencloud.com/billing/subscription/token-plan-individual";
const USER_INFO: &str = "https://home.qwencloud.com/tool/user/info.json";
const USAGE_API: &str = "zeldaHttp.apikeyMgr./tokenplan/personal/api/v2/usage";
const SUBSCRIPTION_API: &str = "zeldaHttp.apikeyMgr./tokenplan/personal/api/v2/subscription";
const COMMODITY_CODE: &str = "sfm_tokenplansolo_public_intl";

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

fn instant_from_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let whole = seconds.floor();
    let mut secs = whole as i64;
    let mut nanos = ((seconds - whole) * 1_000_000_000.0).round() as i64;
    if nanos >= 1_000_000_000 {
        secs = secs.checked_add(1)?;
        nanos -= 1_000_000_000;
    }
    if !(0..1_000_000_000).contains(&nanos) {
        return None;
    }
    DateTime::from_timestamp(secs, nanos as u32)
}

fn instant_from_millis(millis: f64) -> Option<Instant> {
    instant_from_seconds(millis / 1_000.0)
}

fn is_sign_in_page(html: &str) -> bool {
    let page = html.to_lowercase();
    [
        "passport.alibabacloud.com",
        "signin.aliyun.com",
        "account.alibabacloud.com/login",
        "login.qwencloud.com",
    ]
    .iter()
    .any(|needle| page.contains(needle))
        || (page.contains("login") && page.contains("password") && page.contains("sign in"))
}

fn security_token_in_page(html: &str) -> Option<String> {
    let patterns = [
        r#""secToken"\s*:\s*"([^"]+)""#,
        r#""sec_token"\s*:\s*"([^"]+)""#,
        r#"secToken['"]?\s*[:=]\s*['"]([^'"]+)['"]"#,
        r#"sec_token['"]?\s*[:=]\s*['"]([^'"]+)['"]"#,
        r#"csrfToken['"]?\s*[:=]\s*['"]([^'"]+)['"]"#,
    ];
    for pattern in patterns {
        let Ok(expression) = Regex::new(pattern) else {
            continue;
        };
        let Some(captures) = expression.captures(html) else {
            continue;
        };
        let Some(found) = captures.get(1) else {
            continue;
        };
        let token = found.as_str().trim_matches([' ', '\t']);
        if !token.is_empty() {
            return Some(token.to_owned());
        }
    }
    None
}

fn cookie_value(name: &str, header: &str) -> Option<String> {
    for part in header.split(';') {
        let pair = part.trim_matches([' ', '\t']);
        let prefix = format!("{name}=");
        if let Some(value) = pair.strip_prefix(&prefix) {
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

fn form(fields: &[(&str, &str)]) -> Vec<u8> {
    let escape = |text: &str| -> String {
        let mut out = String::new();
        for byte in text.bytes() {
            let unreserved = byte.is_ascii_alphanumeric() || b"-._~".contains(&byte);
            if unreserved {
                out.push(byte as char);
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        out
    };
    fields
        .iter()
        .map(|(name, value)| format!("{}={}", escape(name), escape(value)))
        .collect::<Vec<_>>()
        .join("&")
        .into_bytes()
}

fn json_quote(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn sorted_entries(map: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut entries: Vec<(&String, &Value)> = map.iter().collect();
    entries.sort_by(|a, b| {
        a.0.to_lowercase()
            .cmp(&b.0.to_lowercase())
            .then_with(|| a.0.cmp(b.0))
    });
    entries
}

fn swift_json(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let parts: Vec<String> = sorted_entries(map)
                .into_iter()
                .map(|(key, item)| format!("{}:{}", json_quote(key), swift_json(item)))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(swift_json).collect();
            format!("[{}]", parts.join(","))
        }
        Value::String(text) => json_quote(text),
        Value::Number(number) => number.to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Null => "null".into(),
    }
}

fn request(api: &str, data: &[(&str, &str)], token: &str, cookie: &str, trace_id: &str) -> Request {
    let Ok(mut url) = Url::parse("https://cs-data.qwencloud.com/data/api.json") else {
        return Request::get("https://cs-data.qwencloud.com/data/api.json");
    };
    url.query_pairs_mut()
        .append_pair("action", "IntlBroadScopeAspnGateway")
        .append_pair("product", "sfm_bailian")
        .append_pair("api", api)
        .append_pair("_v", "undefined");
    let mut cornerstone = Map::new();
    cornerstone.insert("feTraceId".into(), Value::String(trace_id.into()));
    cornerstone.insert("feURL".into(), Value::String(PAGE.into()));
    cornerstone.insert("protocol".into(), Value::String("V2".into()));
    cornerstone.insert("console".into(), Value::String("ONE_CONSOLE".into()));
    cornerstone.insert("productCode".into(), Value::String("p_efm".into()));
    cornerstone.insert("domain".into(), Value::String("home.qwencloud.com".into()));
    cornerstone.insert("consoleSite".into(), Value::String("QWENCLOUD".into()));
    cornerstone.insert("userNickName".into(), Value::String(String::new()));
    cornerstone.insert("userPrincipalName".into(), Value::String(String::new()));
    cornerstone.insert("xsp_lang".into(), Value::String("en-US".into()));
    if let Some(browser) = cookie_value("cna", cookie) {
        cornerstone.insert("X-Anonymous-Id".into(), Value::String(browser));
    }
    let mut payload = Map::new();
    for (key, value) in data {
        payload.insert((*key).into(), Value::String((*value).into()));
    }
    payload.insert("cornerstoneParam".into(), Value::Object(cornerstone));
    let mut envelope = Map::new();
    envelope.insert("Api".into(), Value::String(api.into()));
    envelope.insert("V".into(), Value::String("1.0".into()));
    envelope.insert("Data".into(), Value::Object(payload));
    let params = swift_json(&Value::Object(envelope));

    let body = form(&[
        ("product", "sfm_bailian"),
        ("action", "IntlBroadScopeAspnGateway"),
        ("sec_token", token),
        ("region", "ap-southeast-1"),
        ("language", "en-US"),
        ("params", &params),
    ]);
    let mut request = Request::get(url.to_string());
    request.method = "POST".into();
    request.body = Some(body);
    request.timeout = Duration::from_secs(15);
    request.headers.insert(
        "Content-Type".into(),
        "application/x-www-form-urlencoded".into(),
    );
    request
        .headers
        .insert("Accept".into(), "application/json, text/plain, */*".into());
    request.headers.insert("Cookie".into(), cookie.into());
    request.headers.insert("Origin".into(), ORIGIN.into());
    request.headers.insert("Referer".into(), PAGE.into());
    request
        .headers
        .insert("X-Requested-With".into(), "XMLHttpRequest".into());
    if let Some(csrf) =
        cookie_value("login_aliyunid_csrf", cookie).or_else(|| cookie_value("csrf", cookie))
    {
        request.headers.insert("x-xsrf-token".into(), csrf.clone());
        request.headers.insert("x-csrf-token".into(), csrf);
    }
    request
}

fn expanded(value: &Value) -> Value {
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                if let Ok(inner) = serde_json::from_str::<Value>(trimmed) {
                    return expanded(&inner);
                }
            }
            value.clone()
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), expanded(item)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(expanded).collect()),
        _ => value.clone(),
    }
}

fn first_object<'a>(
    value: &'a Value,
    into_arrays: bool,
    predicate: &mut dyn FnMut(&'a Map<String, Value>) -> bool,
) -> Option<&'a Map<String, Value>> {
    if let Some(object) = value.as_object() {
        if predicate(object) {
            return Some(object);
        }
        for nested in object.values() {
            if let Some(found) = first_object(nested, into_arrays, predicate) {
                return Some(found);
            }
        }
    } else if into_arrays {
        if let Some(array) = value.as_array() {
            for nested in array {
                if let Some(found) = first_object(nested, into_arrays, predicate) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn string_value(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn first_string(keys: &[&str], value: &Value) -> Option<String> {
    let mut result = None;
    first_object(value, true, &mut |object| {
        result = keys.iter().find_map(|key| string_value(object.get(*key)));
        result.is_some()
    });
    result
}

fn number(value: &Value) -> Option<f64> {
    let parsed = match value {
        Value::Number(inner) => inner.as_f64()?,
        Value::String(text) => text.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    parsed.is_finite().then_some(parsed)
}

fn int_exactly(value: f64) -> Option<i64> {
    if !value.is_finite() || value.fract() != 0.0 {
        return None;
    }
    if !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&value) {
        return None;
    }
    Some(value as i64)
}

fn first_int(keys: &[&str], value: &Value) -> Option<i64> {
    let mut result = None;
    first_object(value, true, &mut |object| {
        result = keys
            .iter()
            .find_map(|key| object.get(*key).and_then(number).and_then(int_exactly));
        result.is_some()
    });
    result
}

#[derive(PartialEq, Eq)]
enum Failure {
    SignedOut,
    Failed,
}

fn failure(tree: &Value) -> Option<Failure> {
    let mut frame = None;
    first_object(tree, true, &mut |object| {
        let mismatch = ["successResponse", "success", "Success"]
            .iter()
            .any(|key| object.get(*key).and_then(Value::as_bool) == Some(false));
        if mismatch {
            frame = Some(object);
            true
        } else {
            false
        }
    });
    let code_keys = ["errorCode", "code", "Code", "status", "statusCode"];
    let message_keys = ["errorMsg", "message", "Message", "msg", "statusMessage"];
    let frame_value = frame.map(|object| Value::Object(object.clone()));
    let code = frame_value
        .as_ref()
        .and_then(|value| first_string(&code_keys, value))
        .or_else(|| first_string(&code_keys, tree));
    let message = frame_value
        .as_ref()
        .and_then(|value| first_string(&message_keys, value))
        .or_else(|| first_string(&message_keys, tree));
    let said = [code, message]
        .into_iter()
        .flatten()
        .map(|text| text.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");

    let sign_in = [
        "needlogin",
        "login",
        "tokenerror",
        "request has expired",
        "refresh page",
        "请求已经过期",
    ];
    let refused = [
        "notauthorised",
        "notauthorized",
        "not authorised",
        "not authorized",
        "unauthorised",
        "unauthorized",
        "access denied",
        "forbidden",
    ];
    if sign_in.iter().any(|needle| said.contains(needle)) {
        return Some(Failure::SignedOut);
    }
    if !said.contains("workspace.notauthori") && refused.iter().any(|needle| said.contains(needle))
    {
        return Some(Failure::SignedOut);
    }
    if frame.is_some() {
        return Some(Failure::Failed);
    }
    if let Some(status) = first_int(
        &["statusCode", "status_code", "code", "httpStatusCode"],
        tree,
    ) {
        if status != 0 && status != 200 {
            return Some(if status == 401 || status == 403 {
                Failure::SignedOut
            } else {
                Failure::Failed
            });
        }
    }
    None
}

struct Rolling {
    key: &'static str,
    reset: &'static str,
    id: &'static str,
    kind: Kind,
    seconds: i64,
    reports_length: bool,
}

const ROLLING: [Rolling; 3] = [
    Rolling {
        key: "per5HourPercentage",
        reset: "per5HourResetTime",
        id: "fiveHour",
        kind: Kind::FiveHour,
        seconds: 18_000,
        reports_length: true,
    },
    Rolling {
        key: "per1WeekPercentage",
        reset: "per1WeekResetTime",
        id: "weekly",
        kind: Kind::Weekly,
        seconds: 604_800,
        reports_length: true,
    },
    Rolling {
        key: "per1MonthPercentage",
        reset: "per1MonthResetTime",
        id: "monthly",
        kind: Kind::Monthly,
        seconds: 2_592_000,
        reports_length: false,
    },
];

fn rolling_windows(tree: &Value, prefix: &str, now: Instant) -> Vec<UsageWindow> {
    let keys: HashSet<&str> = ROLLING.iter().map(|window| window.key).collect();
    let mut usage = None;
    first_object(tree, true, &mut |object| {
        if keys.iter().any(|key| object.contains_key(*key)) {
            usage = Some(object);
            true
        } else {
            false
        }
    });
    let Some(usage) = usage else {
        return vec![];
    };
    let mut windows = Vec::new();
    for spec in &ROLLING {
        let Some(ratio) = usage
            .get(spec.key)
            .and_then(number)
            .filter(|ratio| *ratio >= 0.0)
        else {
            continue;
        };
        let reset = usage
            .get(spec.reset)
            .and_then(number)
            .and_then(instant_from_millis)
            .filter(|at| *at > now);
        let mut window = UsageWindow::new(
            format!("{prefix}.{}", spec.id),
            spec.kind,
            ratio,
            spec.seconds,
            reset,
        );
        window.reports_length = spec.reports_length;
        window.is_exhausted = ratio >= 1.0;
        windows.push(window);
    }
    windows
}

fn reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let parsed = serde_json::from_slice::<Value>(data)
        .ok()
        .filter(|value| value.is_object() || value.is_array());
    let tree = parsed.as_ref().map(expanded).and_then(|value| match value {
        Value::Object(_) => Some(value),
        _ => None,
    });
    let Some(tree) = tree else {
        let prefix = data.get(..data.len().min(4_096)).unwrap_or(data);
        let text = String::from_utf8_lossy(prefix).to_lowercase();
        let reason = if text.contains("<html") && is_sign_in_page(&text) {
            Unavailability::SessionExpired
        } else {
            Unavailability::UnreadableReply
        };
        return unavailable(account, reason);
    };

    match failure(&tree) {
        Some(Failure::SignedOut) => {
            return unavailable(account, Unavailability::SessionExpired);
        }
        Some(Failure::Failed) => return unavailable(account, Unavailability::ServerError),
        None => {}
    }

    let windows = rolling_windows(&tree, "qwenCloud", now);
    if !windows.is_empty() {
        let mut usage = ProviderUsage::new(account, State::Live, Some(now));
        usage.windows = windows;
        return usage;
    }
    if first_int(&["TotalCount", "totalCount"], &tree) == Some(0) {
        return unavailable(account, Unavailability::NoPlan);
    }
    unavailable(account, Unavailability::NoLimitsReported)
}

fn plan_name(data: &[u8]) -> Option<String> {
    let parsed = serde_json::from_slice::<Value>(data)
        .ok()
        .filter(|value| value.is_object() || value.is_array())?;
    let tree = expanded(&parsed);
    let code = first_string(&["specCode", "spec_code", "planName", "plan_name"], &tree)?;
    let lowered = code.to_lowercase();
    if ["lite", "standard", "pro", "max"].contains(&lowered.as_str()) {
        let mut chars = lowered.chars();
        let first = chars.next()?;
        Some(first.to_uppercase().collect::<String>() + chars.as_str())
    } else {
        Some(code)
    }
}

async fn reply(ctx: &FetchContext<'_>, request: Request) -> Result<Response, Unavailability> {
    match ctx.env.http.send(request).await {
        Ok(reply) => Ok(reply),
        Err(_) => Err(Unavailability::Unreachable),
    }
}

async fn security_token(ctx: &FetchContext<'_>, cookie: &str) -> Result<String, Unavailability> {
    let mut page_failure: Option<Unavailability> = None;
    let mut page = Request::get(PAGE);
    page.headers
        .insert("Accept".into(), "text/html,application/xhtml+xml".into());
    page.headers.insert("Cookie".into(), cookie.into());
    page.timeout = Duration::from_secs(15);
    match reply(ctx, page).await {
        Err(reason) => page_failure = Some(reason),
        Ok(response) if response.status == 200 => {
            if let Ok(html) = std::str::from_utf8(&response.body) {
                if !is_sign_in_page(html) {
                    if let Some(token) = security_token_in_page(html) {
                        return Ok(token);
                    }
                }
            }
        }
        Ok(response) => {
            if (500..600).contains(&response.status) {
                page_failure = Some(Unavailability::ServerError);
            }
        }
    }

    if let Some(token) = cookie_value("sec_token", cookie) {
        return Ok(token);
    }

    let mut info = Request::get(USER_INFO);
    info.headers
        .insert("Accept".into(), "application/json, text/plain, */*".into());
    info.headers.insert("Cookie".into(), cookie.into());
    info.timeout = Duration::from_secs(15);
    if let Ok(response) = reply(ctx, info).await {
        if response.status == 200 {
            if let Ok(value) = serde_json::from_slice::<Value>(&response.body) {
                let tree = expanded(&value);
                if let Some(token) =
                    first_string(&["secToken", "sec_token", "csrfToken", "token"], &tree)
                {
                    return Ok(token);
                }
            }
        }
    }
    Err(page_failure.unwrap_or(Unavailability::SessionExpired))
}

async fn ask(
    ctx: &FetchContext<'_>,
    api: &str,
    data: &[(&str, &str)],
    token: &str,
    cookie: &str,
) -> Result<Vec<u8>, Unavailability> {
    let trace_id = (ctx.env.trace_id)();
    let response = reply(ctx, request(api, data, token, cookie, &trace_id)).await?;
    if (300..400).contains(&response.status) {
        return Err(Unavailability::SessionExpired);
    }
    profile_http::classify(response, Unavailability::SessionExpired)
}

#[async_trait]
impl UsageProvider for QwenCloud {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx.trimmed_credential().map(str::to_owned) else {
            return unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let token = match security_token(&ctx, &cookie).await {
            Ok(token) => token,
            Err(reason) => return unavailable(ctx.account, reason),
        };
        let usage_data = match ask(&ctx, USAGE_API, &[], &token, &cookie).await {
            Ok(data) => data,
            Err(reason) => return unavailable(ctx.account, reason),
        };
        let found = reading(&usage_data, ctx.account.clone(), ctx.env.clock.now());
        if !matches!(found.state, State::Live) {
            return found;
        }
        if let Ok(subscription) = ask(
            &ctx,
            SUBSCRIPTION_API,
            &[("commodityCode", COMMODITY_CODE)],
            &token,
            &cookie,
        )
        .await
        {
            if let Some(plan) = plan_name(&subscription) {
                let at = found.observed_at.unwrap_or_else(|| ctx.env.clock.now());
                let mut usage = ProviderUsage::new(ctx.account, State::Live, Some(at));
                usage.windows = found.windows;
                usage.plan = Some(plan);
                return usage;
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::ProviderId;

    fn now() -> Instant {
        DateTime::from_timestamp(1_700_000_000, 0).unwrap_or_default()
    }
    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::QwenCloud)
    }

    // QwenCloudTests.windows
    #[test]
    fn windows_fixture() {
        let data = include_bytes!("../../../../../Tests/PulseTests/Fixtures/qwen-cloud-usage.json");
        let usage = reading(data, account(), now());
        assert_eq!(usage.state, State::Live);
        let kinds: Vec<Kind> = usage.windows.iter().map(|w| w.kind).collect();
        assert_eq!(kinds, [Kind::FiveHour, Kind::Weekly]);
        let fractions: Vec<f64> = usage.windows.iter().map(|w| w.used_fraction).collect();
        assert_eq!(fractions, [0.03, 0.01]);
        assert_eq!(
            usage.windows[0].resets_at,
            DateTime::from_timestamp(1_700_003_600, 0)
        );
        assert_eq!(
            usage.windows[1].resets_at,
            DateTime::from_timestamp(1_700_086_400, 0)
        );
    }

    // QwenCloudTests.monthly
    #[test]
    fn monthly() {
        let data = br#"{"data":{"per1MonthPercentage":0.4,"per1MonthResetTime":1701000000000}}"#;
        let usage = reading(data, account(), now());
        assert_eq!(usage.windows.len(), 1);
        assert_eq!(usage.windows[0].kind, Kind::Monthly);
        assert!(!usage.windows[0].reports_length);
    }

    // QwenCloudTests.plan
    #[test]
    fn plan() {
        let data =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/qwen-cloud-subscription.json");
        assert_eq!(plan_name(data).as_deref(), Some("Standard"));
        assert_eq!(plan_name(b"{}"), None);
    }

    // QwenCloudTests.noSubscription
    #[test]
    fn no_subscription() {
        let data = include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qwen-cloud-no-subscription.json"
        );
        let usage = reading(data, account(), now());
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoPlan
            }
        );
    }

    // QwenCloudTests.signedOut
    #[test]
    fn signed_out_replies() {
        for text in [
            r#"{"code":"ConsoleNeedLogin","message":"You need to log in.","successResponse":false}"#,
            r#"{"statusCode":403,"message":"Forbidden"}"#,
            r#"{"code":"200","data":{"success":false,"errorCode":"PostonlyOrTokenError","errorMsg":"refresh page"},"successResponse":true}"#,
        ] {
            let usage = reading(text.as_bytes(), account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::SessionExpired
                }
            );
        }
    }

    // QwenCloudTests.workspace
    #[test]
    fn workspace_permission() {
        let text = r#"{"code":"200","data":{"success":false,"errorCode":"BailianGateway.Workspace.NotAuthorised"},"successResponse":true}"#;
        let usage = reading(text.as_bytes(), account(), now());
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::ServerError
            }
        );
    }

    // QwenCloudTests.unreadable
    #[test]
    fn unreadable() {
        let usage = reading(b"not-json", account(), now());
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::UnreadableReply
            }
        );
        let page = "<html><a href=\"https://passport.alibabacloud.com/login\">Sign in</a></html>";
        let usage = reading(page.as_bytes(), account(), now());
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::SessionExpired
            }
        );
    }

    // QwenCloudTests.noFigures
    #[test]
    fn no_figures() {
        let usage = reading(
            br#"{"data":{"per5HourPercentage":-0.2,"per1WeekPercentage":null}}"#,
            account(),
            now(),
        );
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // QwenCloudTests.securityToken
    #[test]
    fn security_token_forms() {
        assert_eq!(
            security_token_in_page(r#"<script>sec_token = "abc+/=";</script>"#).as_deref(),
            Some("abc+/=")
        );
        assert_eq!(
            security_token_in_page(r#"{"secToken":"xyz"}"#).as_deref(),
            Some("xyz")
        );
        assert_eq!(security_token_in_page("<html></html>"), None);
    }

    // QwenCloudTests.form
    #[test]
    fn form_escapes_reserved_characters() {
        let body = form(&[("sec_token", "a+b&c=d/東"), ("params", r#"{"Api":"x"}"#)]);
        assert_eq!(
            String::from_utf8_lossy(&body),
            "sec_token=a%2Bb%26c%3Dd%2F%E6%9D%B1&params=%7B%22Api%22%3A%22x%22%7D"
        );
    }

    // QwenCloudTests.request
    #[test]
    fn gateway_request() {
        let cookie = "login_qwencloud_ticket=t; login_aliyunid_csrf=c1; cna=anon";
        let request = request(
            USAGE_API,
            &[],
            "tok",
            cookie,
            "00000000-0000-4000-8000-000000000001",
        );
        let url = Url::parse(&request.url).unwrap();
        assert_eq!(url.host_str(), Some("cs-data.qwencloud.com"));
        assert_eq!(request.method, "POST");
        assert_eq!(request.header("Cookie"), Some(cookie));
        assert_eq!(request.header("x-csrf-token"), Some("c1"));
        let body = request.body.as_deref().unwrap_or_default();
        let body = String::from_utf8_lossy(body);
        assert!(body.contains("sec_token=tok"));
        assert!(body.contains("product=sfm_bailian"));
        assert!(body.contains("X-Anonymous-Id%22%3A%22anon"));
    }

    // QwenCloudTests.cookies
    #[test]
    fn cookies_are_kept_by_name() {
        let names = [
            "login_qwencloud_ticket|login_aliyunid_ticket|qwen_sso_ticket",
            "login_current_pk",
            "login_aliyunid_pk",
            "login_aliyunid_csrf",
            "csrf",
            "cna",
            "sec_token",
        ];
        let keep = |header: &str| -> Option<String> {
            let first = names.first()?;
            let required: Vec<&str> = first.split('|').collect();
            let patterns: Vec<&str> = names.iter().flat_map(|n| n.split('|')).collect();
            let mut seen = HashSet::new();
            let mut pairs = Vec::new();
            for part in header.split(';') {
                let trimmed = part.trim_matches([' ', '\t']);
                let Some((name, value)) = trimmed.split_once('=') else {
                    continue;
                };
                if value.is_empty() || !patterns.contains(&name) {
                    continue;
                }
                if seen.insert(name) {
                    pairs.push((name, value));
                }
            }
            if !pairs.iter().any(|(name, _)| required.contains(name)) {
                return None;
            }
            Some(
                pairs
                    .into_iter()
                    .map(|(n, v)| format!("{n}={v}"))
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        };
        assert_eq!(
            keep("login_qwencloud_ticket=t; tracking=x; cna=anon").as_deref(),
            Some("login_qwencloud_ticket=t; cna=anon")
        );
        assert_eq!(keep("cna=anon"), None);
    }
}

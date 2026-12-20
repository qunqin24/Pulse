use crate::{Billing, Credential, FetchContext, ProviderMeta, Site, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::DateTime;
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageScope, UsageSource,
    UsageWindow,
};
use serde_json::{Map, Value};

pub struct MiniMax;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Minimax,
    display_name: "MiniMax",
    billing: Billing::Subscription,
    icon_resource: "minimax",
    credential: Credential::ApiKey { optional: false },
    brand_colour: Some(0xE8483F),
    routes: &[UsageSource::Automatic],
    sites: &[
        Site {
            id: "international",
            name: "minimax.io",
            host: "api.minimax.io",
            sign_in: "",
            cookies: &[],
        },
        Site {
            id: "china",
            name: "minimaxi.com",
            host: "api.minimaxi.com",
            sign_in: "",
            cookies: &[],
        },
    ],
    setup_slug: "minimax",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const PLAN_KEYS: [&str; 4] = [
    "current_subscribe_title",
    "plan_name",
    "combo_title",
    "current_plan_title",
];
const BALANCE_KEYS: [&str; 5] = [
    "points_balance",
    "point_balance",
    "credits_balance",
    "credit_balance",
    "balance",
];

fn api_host(site_id: Option<&str>) -> &'static str {
    match site_id {
        Some("china") => "https://api.minimaxi.com",
        _ => "https://api.minimax.io",
    }
}

fn scope(site_id: Option<&str>, key: Option<&str>) -> Option<UsageScope> {
    let trimmed = key?.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(UsageScope {
        route: pulse_model::UsageRoute::Endpoint,
        organization: Some(api_host(site_id).to_owned()),
        identity: Some(profile_http::fingerprint(trimmed)),
    })
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn status_verdict(base: Option<&Map<String, Value>>) -> Option<Unavailability> {
    let status = number(base.and_then(|b| b.get("status_code"))).unwrap_or(0.0);
    if status == 0.0 {
        return None;
    }
    let said = base
        .and_then(|b| b.get("status_msg"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    let credential = status == 1004.0
        || ["token", "auth", "login", "cookie", "credential"]
            .iter()
            .any(|word| said.contains(word));
    Some(if credential {
        Unavailability::ApiKeyRefused
    } else {
        Unavailability::ServerError
    })
}

fn first(payload: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(Value::String(text)) = payload.get(*key) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn has_balance(payload: &Map<String, Value>, keys: &[&str]) -> bool {
    keys.iter()
        .filter_map(|key| number(payload.get(*key)))
        .any(|points| points > 0.0)
}

fn instant_from_epoch_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let millis = (seconds * 1000.0).round();
    if !millis.is_finite() || millis < i64::MIN as f64 || millis > i64::MAX as f64 {
        return None;
    }
    DateTime::from_timestamp_millis(millis as i64)
}

fn is_unavailable(status: Option<f64>, total: Option<f64>, remaining_percent: Option<f64>) -> bool {
    status == Some(3.0) && total.unwrap_or(0.0) == 0.0 && remaining_percent.unwrap_or(0.0) >= 100.0
}

fn spent(percent_remaining: Option<f64>, total: Option<f64>, left: Option<f64>) -> Option<f64> {
    if let Some(percent) = percent_remaining {
        return Some((100.0 - percent).clamp(0.0, 100.0));
    }
    let total = total?;
    if total.is_nan() || total <= 0.0 {
        return None;
    }
    let left = left?;
    Some(((total - left) / total * 100.0).clamp(0.0, 100.0))
}

fn kind_for_seconds(seconds: i64) -> Kind {
    match seconds {
        18_000 => Kind::FiveHour,
        604_800 => Kind::Weekly,
        2_592_000 => Kind::Monthly,
        _ => Kind::Other { seconds },
    }
}

fn interval(
    model: &Map<String, Value>,
    scope: Option<&str>,
    key: &str,
    provider: ProviderId,
) -> Option<UsageWindow> {
    let status = number(model.get("current_interval_status"));
    let total = number(model.get("current_interval_total_count"));
    let remaining = number(model.get("current_interval_remaining_percent"));
    if is_unavailable(status, total, remaining) {
        return None;
    }
    let used = spent(
        remaining,
        total,
        number(model.get("current_interval_usage_count")),
    )?;
    let start = number(model.get("start_time"))?;
    let end = number(model.get("end_time"))?;
    if start.is_nan() || end.is_nan() || end <= start {
        return None;
    }
    let seconds_figure = (end - start) / 1000.0;
    if !seconds_figure.is_finite() || seconds_figure <= 0.0 || seconds_figure > i64::MAX as f64 {
        return None;
    }
    let seconds = seconds_figure as i64;
    if seconds <= 0 {
        return None;
    }
    let mut window = UsageWindow::new(
        format!("{}.{}.interval", provider.raw(), key),
        kind_for_seconds(seconds),
        used / 100.0,
        seconds,
        instant_from_epoch_seconds(end / 1000.0),
    );
    window.scope = scope.map(str::to_owned);
    Some(window)
}

fn weekly(
    model: &Map<String, Value>,
    scope: Option<&str>,
    key: &str,
    provider: ProviderId,
) -> Option<UsageWindow> {
    let status = number(model.get("current_weekly_status"));
    let total = number(model.get("current_weekly_total_count"));
    let remaining = number(model.get("current_weekly_remaining_percent"));
    if is_unavailable(status, total, remaining) {
        return None;
    }
    let used = spent(
        remaining,
        total,
        number(model.get("current_weekly_usage_count")),
    )?;
    let mut window = UsageWindow::new(
        format!("{}.{}.weekly", provider.raw(), key),
        Kind::Weekly,
        used / 100.0,
        7 * 86_400,
        number(model.get("weekly_end_time")).and_then(|ms| instant_from_epoch_seconds(ms / 1000.0)),
    );
    window.scope = scope.map(str::to_owned);
    Some(window)
}

fn windows(payload: &Map<String, Value>, provider: ProviderId) -> Vec<UsageWindow> {
    let models: Vec<&Map<String, Value>> = payload
        .get("model_remains")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_object)
                .collect::<Vec<_>>()
        })
        .filter(|items| {
            payload
                .get("model_remains")
                .and_then(Value::as_array)
                .is_some_and(|raw| raw.len() == items.len())
        })
        .unwrap_or_default();
    let mut result = vec![];
    for (index, model) in models.iter().enumerate() {
        let name = model
            .get("model_name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        let scope = name
            .as_deref()
            .filter(|name| name.to_lowercase() != "general")
            .map(str::to_owned);
        let key = name.clone().unwrap_or_else(|| format!("lane{index}"));
        if let Some(window) = interval(model, scope.as_deref(), &key, provider) {
            result.push(window);
        }
        if let Some(window) = weekly(model, scope.as_deref(), &key, provider) {
            result.push(window);
        }
    }
    result.sort_by_key(|w| w.window_seconds);
    result
}

enum Attempt {
    Success(Box<ProviderUsage>),
    NotFound,
    Failed(Unavailability),
}

async fn attempt(ctx: &FetchContext<'_>, endpoint: String, key: &str) -> Attempt {
    use Unavailability::*;
    let reply = match ctx.env.http.send(profile_http::bearer(endpoint, key)).await {
        Ok(reply) => reply,
        Err(_) => return Attempt::Failed(Unreachable),
    };
    match reply.status {
        200 => (),
        404 => return Attempt::NotFound,
        401 | 403 => return Attempt::Failed(ApiKeyRefused),
        429 => return Attempt::Failed(RateLimited),
        _ => return Attempt::Failed(ServerError),
    }
    let root = match serde_json::from_slice::<Value>(&reply.body) {
        Ok(Value::Object(map)) => map,
        _ => return Attempt::Failed(UnreadableReply),
    };
    let base = root.get("base_resp").and_then(Value::as_object);
    if let Some(verdict) = status_verdict(base) {
        return Attempt::Failed(verdict);
    }
    let payload = match root.get("data") {
        Some(Value::Object(map)) => map.clone(),
        _ => root.clone(),
    };
    let windows = windows(&payload, ProviderId::Minimax);
    if windows.is_empty() {
        return Attempt::Failed(NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(ctx.env.clock.now()));
    usage.windows = windows;
    usage.plan = first(&payload, &PLAN_KEYS);
    usage.has_balance = has_balance(&payload, &BALANCE_KEYS);
    Attempt::Success(Box::new(usage))
}

#[async_trait]
impl UsageProvider for MiniMax {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let key = ctx.credential.as_deref().filter(|key| !key.is_empty());
        let host = api_host(ctx.site.map(|site| site.id));
        let mut usage = match key {
            None => ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyMissing),
            Some(key) => {
                let endpoints = [
                    format!("{host}/v1/token_plan/remains"),
                    format!("{host}/v1/api/openplatform/coding_plan/remains"),
                ];
                let mut first_problem = None;
                let mut answered: Option<ProviderUsage> = None;
                for endpoint in endpoints {
                    match attempt(&ctx, endpoint, key).await {
                        Attempt::Success(usage) => {
                            answered = Some(*usage);
                            break;
                        }
                        Attempt::NotFound => continue,
                        Attempt::Failed(reason) => {
                            first_problem.get_or_insert(reason);
                        }
                    }
                }
                answered.unwrap_or_else(|| {
                    ProviderUsage::unavailable(
                        ctx.account.clone(),
                        first_problem.unwrap_or(Unavailability::Unreachable),
                    )
                })
            }
        };
        usage.source_scope = scope(ctx.site.map(|site| site.id), ctx.credential.as_deref());
        usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(json: &str) -> Map<String, Value> {
        match serde_json::from_str(json).unwrap() {
            Value::Object(map) => map,
            _ => panic!("object"),
        }
    }

    // MiniMaxParsingTests.statusZeroIsNoProblem, status1004IsCredentialOthersAreServerError,
    // statusMessageNamingCredentialIsRead
    #[test]
    fn statuses() {
        assert_eq!(status_verdict(Some(&map(r#"{"status_code":0}"#))), None);
        assert_eq!(status_verdict(None), None);
        assert_eq!(
            status_verdict(Some(&map(r#"{"status_code":1004}"#))),
            Some(Unavailability::ApiKeyRefused)
        );
        assert_eq!(
            status_verdict(Some(&map(
                r#"{"status_code":2013,"status_msg":"internal error"}"#
            ))),
            Some(Unavailability::ServerError)
        );
        assert_eq!(
            status_verdict(Some(&map(
                r#"{"status_code":2049,"status_msg":"invalid API token"}"#
            ))),
            Some(Unavailability::ApiKeyRefused)
        );
    }

    // MiniMaxParsingTests.planNameIsFirstFieldThatCarriesOne, creditBalanceReadsAStringFigure,
    // zeroOrAbsentBalanceDrawsNothing
    #[test]
    fn plan_and_balance() {
        let payload =
            map(r#"{"plan_name":"","combo_title":"  ","current_plan_title":"Coding Plan"}"#);
        assert_eq!(first(&payload, &PLAN_KEYS).as_deref(), Some("Coding Plan"));
        let fixture = match serde_json::from_str::<Value>(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../Tests/PulseTests/Fixtures/minimax-normal.json"
        )))
        .unwrap()
        {
            Value::Object(root) => match root.get("data") {
                Some(Value::Object(data)) => data.clone(),
                _ => root,
            },
            _ => panic!("fixture"),
        };
        assert_eq!(first(&fixture, &PLAN_KEYS).as_deref(), Some("Pro Plan"));
        assert!(has_balance(&fixture, &BALANCE_KEYS));
        assert!(!has_balance(&map(r#"{"points_balance":0}"#), &BALANCE_KEYS));
        assert!(!has_balance(&map(r#"{}"#), &BALANCE_KEYS));
    }

    // MiniMaxParsingTests.normalReplyGivesTwoWindows, remainingPercentIsInvertedRegardlessOfType,
    // intervalLengthIsMeasuredFromTimestamps, weeklyWindowNamesItsOwnLength,
    // unavailableLaneDrawsNothing
    #[test]
    fn normal_windows() {
        let fixture: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../Tests/PulseTests/Fixtures/minimax-normal.json"
        )))
        .unwrap();
        let root = fixture.as_object().unwrap();
        let payload = root.get("data").unwrap().as_object().unwrap();
        let result = windows(payload, ProviderId::Minimax);
        assert_eq!(
            result.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec![
                "minimax.general.interval",
                "minimax.general.weekly",
                "minimax.creative-writer.interval"
            ]
        );
        assert_eq!(result[0].scope, None);
        assert_eq!(result[2].scope.as_deref(), Some("creative-writer"));
        assert!((result[0].used_fraction - 0.04).abs() < 1e-6);
        assert!((result[1].used_fraction - 0.25).abs() < 1e-6);
        assert_eq!(result[0].kind, Kind::FiveHour);
        assert_eq!(result[0].window_seconds, 5 * 3600);
        assert_eq!(result[2].kind, Kind::Monthly);
        assert_eq!(result[2].window_seconds, 30 * 86_400);
        assert_eq!(result[1].kind, Kind::Weekly);
        assert_eq!(result[1].window_seconds, 7 * 86_400);
        assert_eq!(
            result[1].resets_at.map(|at| at.timestamp()),
            Some(1_767_830_400)
        );
        assert!(result[1].reports_length);
        assert!(result.iter().all(|w| w.scope.as_deref() != Some("video")));
    }

    // MiniMaxParsingTests.usageCountIsReadAsRemaining, unwrappedReplyIsStillRead
    #[test]
    fn old_endpoint_unwrapped() {
        let fixture: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../Tests/PulseTests/Fixtures/minimax-old-endpoint-unwrapped.json"
        )))
        .unwrap();
        let root = fixture.as_object().unwrap();
        let payload = match root.get("data") {
            Some(Value::Object(data)) => data.clone(),
            _ => root.clone(),
        };
        assert!(payload.get("model_remains").is_some());
        let result = windows(&payload, ProviderId::Minimax);
        assert!((result[0].used_fraction - 0.20).abs() < 1e-6);
    }

    // MiniMaxParsingTests.noModelRemainsProducesNoWindows
    #[test]
    fn no_models() {
        assert!(windows(&map("{}"), ProviderId::Minimax).is_empty());
    }

    // MiniMaxParsingTests.sites, MiniMaxSiteScopeTests.scopeNamesNoKey
    #[test]
    fn sites_and_scope() {
        assert_eq!(api_host(Some("international")), "https://api.minimax.io");
        assert_eq!(api_host(Some("china")), "https://api.minimaxi.com");
        let china = scope(Some("china"), Some("secret-key")).unwrap();
        assert_eq!(
            china.organization.as_deref(),
            Some("https://api.minimaxi.com")
        );
        assert!(!china.identity.as_deref().unwrap().contains("secret"));
        assert!(scope(Some("china"), Some("  ")).is_none());
        assert!(
            scope(Some("china"), Some("secret-key"))
                != scope(Some("international"), Some("secret-key"))
        );
    }
}

use crate::{Billing, Credential, FetchContext, ProviderMeta, Site, UsageProvider, profile_http};
use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, NaiveDate, Utc};
use pulse_model::{
    Expiry, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageRoute,
    UsageScope, UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

pub struct StepFun;

static META: ProviderMeta = ProviderMeta {
    id: ProviderId::StepFun,
    display_name: "StepFun",
    billing: Billing::Subscription,
    icon_resource: "stepfun",
    credential: Credential::SessionCookie {
        host: "platform.stepfun.com",
        cookies: &["Oasis-Token", "Oasis-Webid", "INGRESSCOOKIE"],
    },
    brand_colour: Some(0x0160FF),
    routes: &[UsageSource::Automatic],
    sites: &[
        Site {
            id: "china",
            name: "stepfun.com",
            host: "platform.stepfun.com",
            sign_in: "https://platform.stepfun.com",
            cookies: &["Oasis-Token", "Oasis-Webid", "INGRESSCOOKIE"],
        },
        Site {
            id: "international",
            name: "stepfun.ai",
            host: "platform.stepfun.ai",
            sign_in: "https://platform.stepfun.ai",
            cookies: &["Oasis-Token", "Oasis-Webid", "INGRESSCOOKIE"],
        },
    ],
    setup_slug: "stepfun",
    discovery_paths: &[".stepcode"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepFunSite {
    China,
    International,
}

impl StepFunSite {
    fn from_context(site: Option<&Site>) -> Self {
        match site.map(|site| site.id) {
            Some("international") => Self::International,
            _ => Self::China,
        }
    }
    fn host(self) -> &'static str {
        match self {
            Self::China => "platform.stepfun.com",
            Self::International => "platform.stepfun.ai",
        }
    }
    fn origin(self) -> String {
        format!("https://{}", self.host())
    }
    fn endpoint(self, method: &str) -> String {
        format!(
            "{}/api/step.openapi.devcenter.Dashboard/{method}",
            self.origin()
        )
    }
    fn usage_page(self) -> String {
        format!("{}/plan-usage", self.origin())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    MissingCookie,
    InvalidCookie,
    SessionExpired,
    NoPlan,
    UnreadableReply,
    RateLimited,
    ServerError,
    Unreachable,
}

impl Failure {
    fn reason(self) -> Unavailability {
        match self {
            Self::MissingCookie | Self::InvalidCookie => Unavailability::StepFunSessionMissing,
            Self::SessionExpired => Unavailability::StepFunSessionExpired,
            Self::NoPlan => Unavailability::StepFunNoPlan,
            Self::UnreadableReply => Unavailability::UnreadableReply,
            Self::RateLimited => Unavailability::RateLimited,
            Self::ServerError => Unavailability::ServerError,
            Self::Unreachable => Unavailability::Unreachable,
        }
    }
}

const REQUIRED: [&str; 1] = ["Oasis-Token"];
const OPTIONAL: [&str; 2] = ["Oasis-Webid", "INGRESSCOOKIE"];

fn is_space(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
            ))
}

fn trim_space(text: &str) -> &str {
    text.trim_matches(is_space)
}

pub(crate) fn normalize(input: &str) -> Result<String, Failure> {
    if input.chars().any(|c| !((' '..='~').contains(&c))) {
        return Err(Failure::InvalidCookie);
    }
    let mut header = trim_space(input);
    if header
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("cookie:"))
    {
        header = trim_space(header.get(7..).unwrap_or(""));
    }
    if header.is_empty() {
        return Err(Failure::MissingCookie);
    }
    if header.len() > 32_768 {
        return Err(Failure::InvalidCookie);
    }
    let wanted: HashSet<&str> = REQUIRED.iter().chain(OPTIONAL.iter()).copied().collect();
    let mut kept = Vec::new();
    let mut seen = HashSet::new();
    for pair in header.split(';') {
        if pair.is_empty() {
            continue;
        }
        let mut parts = pair.splitn(2, '=');
        let Some(raw_name) = parts.next() else {
            continue;
        };
        let Some(raw_value) = parts.next() else {
            continue;
        };
        let name = trim_space(raw_name);
        let value = trim_space(raw_value);
        if !wanted.contains(name) {
            continue;
        }
        if value.is_empty() || value.contains('"') || value.contains('\\') || value.contains(' ') {
            return Err(Failure::InvalidCookie);
        }
        if !seen.insert(name) {
            continue;
        }
        kept.push(format!("{name}={value}"));
    }
    if !REQUIRED.iter().all(|name| seen.contains(name)) {
        return Err(Failure::InvalidCookie);
    }
    Ok(kept.join("; "))
}

fn cookie_values(header: &str) -> HashMap<&str, &str> {
    let mut values = HashMap::new();
    for pair in header.split(';') {
        if pair.is_empty() {
            continue;
        }
        let mut parts = pair.splitn(2, '=');
        let Some(raw_name) = parts.next() else {
            continue;
        };
        let Some(raw_value) = parts.next() else {
            continue;
        };
        if raw_name.is_empty() || raw_value.is_empty() {
            continue;
        }
        values.insert(trim_space(raw_name), trim_space(raw_value));
    }
    values
}

fn device_id_in_jwt(jwt: &str) -> Option<String> {
    let parts: Vec<&str> = jwt.split('.').filter(|part| !part.is_empty()).collect();
    if parts.len() < 2 {
        return None;
    }
    let payload = parts.get(1)?.replace('-', "+").replace('_', "/");
    let mut padded = payload;
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    let data = STANDARD.decode(padded).ok()?;
    let claims: Value = serde_json::from_slice(&data).ok()?;
    let id = claims.get("device_id")?.as_str()?;
    (!id.is_empty()).then(|| id.to_owned())
}

fn web_id(header: &str) -> Option<String> {
    let values = cookie_values(header);
    if let Some(webid) = values.get("Oasis-Webid").filter(|webid| !webid.is_empty()) {
        return Some((*webid).to_owned());
    }
    let token = *values.get("Oasis-Token")?;
    let halves: Vec<&str> = token.split("...").collect();
    for half in halves.into_iter().rev() {
        if let Some(id) = device_id_in_jwt(half) {
            return Some(id);
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
struct Bucket {
    total: f64,
    remaining: f64,
    expires_at: Option<Instant>,
    next_reset_at: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq)]
struct CodingWindow {
    remaining_fraction: f64,
    resets_at: Instant,
}

#[derive(Clone, Debug, PartialEq)]
enum Plan {
    Credits {
        buckets: Vec<Bucket>,
        subscription_left: Option<f64>,
        top_up_left: Option<f64>,
    },
    Windows {
        five_hour: Option<CodingWindow>,
        weekly: Option<CodingWindow>,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    plan: Plan,
    plan_name: Option<String>,
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse::<f64>().ok(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn date(value: Option<&Value>) -> Option<Instant> {
    let stamp = number(value)?;
    if !stamp.is_finite() || stamp <= 0.0 {
        return None;
    }
    let millis = if stamp > 10_000_000_000.0 {
        stamp
    } else {
        stamp * 1000.0
    };
    DateTime::<Utc>::from_timestamp_millis(millis.round() as i64)
}

fn window(left: Option<&Value>, reset: Option<&Value>) -> Option<CodingWindow> {
    let resets_at = date(reset)?;
    let remaining = number(left)?;
    if !remaining.is_finite() {
        return None;
    }
    let remaining_fraction = remaining.clamp(0.0, 1.0);
    Some(CodingWindow {
        remaining_fraction,
        resets_at,
    })
}

fn fraction(value: Option<&Value>) -> Option<f64> {
    let value = number(value)?;
    (value.is_finite() && value > 0.0).then_some(value.clamp(0.0, 1.0))
}

fn parse(data: &[u8]) -> Result<Snapshot, Failure> {
    let reply: Value = serde_json::from_slice(data).map_err(|_| Failure::UnreadableReply)?;
    let Some(reply) = reply.as_object() else {
        return Err(Failure::UnreadableReply);
    };
    if number(reply.get("status")) != Some(1.0) {
        let words = ["desc", "message", "code"]
            .iter()
            .filter_map(|key| reply.get(*key).and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        return Err(if words.contains("auth") || words.contains("token") {
            Failure::SessionExpired
        } else {
            Failure::UnreadableReply
        });
    }
    let five_hour = window(
        reply.get("five_hour_usage_left_rate"),
        reply.get("five_hour_usage_reset_time"),
    );
    let weekly = window(
        reply.get("weekly_usage_left_rate"),
        reply.get("weekly_usage_reset_time"),
    );
    if five_hour.is_some() || weekly.is_some() {
        return Ok(Snapshot {
            plan: Plan::Windows { five_hour, weekly },
            plan_name: None,
        });
    }
    let credit = reply
        .get("plan_credit_rate_limit")
        .and_then(Value::as_object);
    let mut buckets = Vec::new();
    if let Some(entries) = credit
        .and_then(|credit| credit.get("credit_buckets"))
        .and_then(Value::as_array)
    {
        for entry in entries.iter().filter_map(Value::as_object) {
            let Some(total) = number(entry.get("credit_total")).filter(|total| *total > 0.0) else {
                continue;
            };
            let Some(residual) =
                number(entry.get("credit_residual")).filter(|residual| *residual >= 0.0)
            else {
                continue;
            };
            buckets.push(Bucket {
                total,
                remaining: if residual < total { residual } else { total },
                expires_at: date(entry.get("expire_at")),
                next_reset_at: date(entry.get("next_reset_at")),
            });
        }
    }
    let subscription_left =
        fraction(credit.and_then(|credit| credit.get("subscription_credit_left_rate")));
    let top_up_left = fraction(credit.and_then(|credit| credit.get("topup_credit_left_rate")));
    if buckets.is_empty() && subscription_left.is_none() {
        return Err(Failure::NoPlan);
    }
    Ok(Snapshot {
        plan: Plan::Credits {
            buckets,
            subscription_left,
            top_up_left,
        },
        plan_name: None,
    })
}

fn plan_name(data: &[u8]) -> Option<String> {
    let reply: Value = serde_json::from_slice(data).ok()?;
    let reply = reply.as_object()?;
    if number(reply.get("status")) != Some(1.0) {
        return None;
    }
    let subscription = reply.get("subscription")?.as_object()?;
    let name = subscription.get("name")?.as_str()?;
    let trimmed = name.trim_matches(char::is_whitespace);
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(40).collect())
}

async fn post(
    ctx: &FetchContext<'_>,
    site: StepFunSite,
    method: &str,
    header: &str,
) -> Result<Vec<u8>, Failure> {
    let mut request = Request::get(site.endpoint(method));
    request.method = "POST".into();
    request.timeout = Duration::from_secs(15);
    request.body = Some(b"{}".to_vec());
    request.headers.insert("Cookie".into(), header.into());
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request.headers.insert("Origin".into(), site.origin());
    request.headers.insert("Referer".into(), site.usage_page());
    request.headers.insert("oasis-appid".into(), "10300".into());
    request
        .headers
        .insert("oasis-platform".into(), "web".into());
    if let Some(webid) = web_id(header) {
        request.headers.insert("oasis-webid".into(), webid);
    }
    request.headers.insert(
        "User-Agent".into(),
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
         (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36"
            .into(),
    );
    let reply = ctx
        .env
        .http
        .send(request)
        .await
        .map_err(|_| Failure::Unreachable)?;
    match reply.status {
        200 => Ok(reply.body),
        401 | 403 => Err(Failure::SessionExpired),
        429 => Err(Failure::RateLimited),
        500..=599 => Err(Failure::ServerError),
        _ => Err(Failure::UnreadableReply),
    }
}

async fn fetch_snapshot(
    ctx: &FetchContext<'_>,
    site: StepFunSite,
    cookie: &str,
) -> Result<Snapshot, Failure> {
    let header = normalize(cookie)?;
    let data = post(ctx, site, "QueryStepPlanRateLimit", &header).await?;
    let mut snapshot = parse(&data)?;
    if let Ok(status) = post(ctx, site, "GetStepPlanStatus", &header).await {
        snapshot.plan_name = plan_name(&status);
    }
    Ok(snapshot)
}

fn scope(site: StepFunSite, cookie: Option<&str>) -> Option<UsageScope> {
    let cookie = cookie.filter(|cookie| !cookie.is_empty())?;
    Some(UsageScope {
        route: UsageRoute::WebSession,
        organization: Some(site.host().to_owned()),
        identity: Some(profile_http::fingerprint(cookie)),
    })
}

fn coding_window(window: &CodingWindow, id: &str, kind: Kind, seconds: i64) -> UsageWindow {
    let mut usage = UsageWindow::new(
        id,
        kind,
        1.0 - window.remaining_fraction,
        seconds,
        Some(window.resets_at),
    );
    usage.is_exhausted = window.remaining_fraction <= 0.0;
    usage
}

fn windows(
    snapshot: &Snapshot,
    now: Instant,
    day: impl Fn(Instant) -> NaiveDate,
) -> Vec<UsageWindow> {
    match &snapshot.plan {
        Plan::Windows { five_hour, weekly } => [
            five_hour
                .as_ref()
                .map(|window| coding_window(window, "stepfun.5h", Kind::FiveHour, 5 * 3600)),
            weekly
                .as_ref()
                .map(|window| coding_window(window, "stepfun.weekly", Kind::Weekly, 7 * 86_400)),
        ]
        .into_iter()
        .flatten()
        .collect(),
        Plan::Credits {
            buckets,
            subscription_left,
            top_up_left,
        } => {
            if !buckets.is_empty() {
                let total: f64 = buckets.iter().map(|bucket| bucket.total).sum();
                let remaining: f64 = buckets.iter().map(|bucket| bucket.remaining).sum();
                let fraction = ((total - remaining) / total).clamp(0.0, 1.0);
                let mut window = UsageWindow::new(
                    "stepfun.credits",
                    Kind::Credits,
                    fraction,
                    30 * 86_400,
                    buckets
                        .iter()
                        .filter_map(|bucket| bucket.next_reset_at)
                        .filter(|at| *at > now)
                        .min(),
                );
                window.reports_length = false;
                window.is_exhausted = remaining <= 0.0;
                let parts: Vec<(f64, Instant)> = buckets
                    .iter()
                    .filter_map(|bucket| bucket.expires_at.map(|at| (bucket.remaining, at)))
                    .collect();
                window.next_expiry = Expiry::soonest(&parts, now, day);
                return vec![window];
            }
            let Some(left) = subscription_left.or(*top_up_left) else {
                return vec![];
            };
            let mut window = UsageWindow::new(
                "stepfun.credits",
                Kind::Credits,
                1.0 - left,
                30 * 86_400,
                None,
            );
            window.reports_length = false;
            window.is_exhausted = left <= 0.0;
            vec![window]
        }
    }
}

async fn read(ctx: &FetchContext<'_>, site: StepFunSite) -> ProviderUsage {
    let Some(cookie) = ctx
        .credential
        .as_deref()
        .filter(|cookie| !cookie.is_empty())
    else {
        return ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::StepFunSessionMissing,
        );
    };
    let snapshot = match fetch_snapshot(ctx, site, cookie).await {
        Ok(snapshot) => snapshot,
        Err(error) => return ProviderUsage::unavailable(ctx.account.clone(), error.reason()),
    };
    let now = ctx.env.clock.now();
    let windows = windows(&snapshot, now, |at| ctx.env.clock.local_day(at));
    if windows.is_empty() {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::StepFunNoPlan);
    }
    let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(now));
    usage.windows = windows;
    usage.plan = snapshot.plan_name;
    usage
}

#[async_trait]
impl UsageProvider for StepFun {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let site = StepFunSite::from_context(ctx.site);
        let cookie = ctx.credential.as_deref();
        let mut usage = read(&ctx, site).await;
        usage.source_scope = scope(site, cookie);
        usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN_PLAN: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/stepfun-token-plan.json");
    const TOKEN_PLAN_TOPUP: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/stepfun-token-plan-topup.json");
    const CODING_PLAN: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/stepfun-coding-plan.json");
    const PLAN_STATUS: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/stepfun-plan-status.json");

    fn now() -> Instant {
        DateTime::from_timestamp(1_790_236_800, 0).unwrap()
    }
    fn at(seconds: i64) -> Instant {
        DateTime::from_timestamp(seconds, 0).unwrap()
    }
    fn day(at: Instant) -> NaiveDate {
        at.date_naive()
    }

    // StepFunParsingTests.normalizeKeepsTheSession
    #[test]
    fn normalize_keeps_the_session() {
        let kept = normalize(
            "Cookie: _ga=GA1.1; Oasis-Token=abc...def; Hm_lvt=1; Oasis-Webid=w1; INGRESSCOOKIE=i1; lang=zh",
        )
        .unwrap();
        assert_eq!(
            kept,
            "Oasis-Token=abc...def; Oasis-Webid=w1; INGRESSCOOKIE=i1"
        );
    }

    // StepFunParsingTests.normalizeRefusesWhatIsNotASession
    #[test]
    fn normalize_refuses_what_is_not_a_session() {
        assert_eq!(
            normalize("Oasis-Webid=w1; lang=zh"),
            Err(Failure::InvalidCookie)
        );
        assert_eq!(normalize("Cookie: "), Err(Failure::MissingCookie));
        assert_eq!(
            normalize("Oasis-Token=abc\r\nX-Injected: 1"),
            Err(Failure::InvalidCookie)
        );
    }

    // StepFunParsingTests.webIDFollowsTheToken
    #[test]
    fn web_id_follows_the_token() {
        assert_eq!(
            web_id("Oasis-Token=a.b.c; Oasis-Webid=w1").as_deref(),
            Some("w1")
        );
        let claims = STANDARD
            .encode(r#"{"device_id":"dev-42"}"#)
            .replace('=', "");
        let token = format!("x.e30.y...h.{claims}.s");
        assert_eq!(
            web_id(&format!("Oasis-Token={token}")).as_deref(),
            Some("dev-42")
        );
        assert_eq!(web_id("Oasis-Token=opaque"), None);
    }

    // StepFunParsingTests.tokenPlan
    #[test]
    fn token_plan() {
        let snapshot = parse(TOKEN_PLAN.as_bytes()).unwrap();
        let windows = windows(&snapshot, now(), day);
        assert_eq!(windows.len(), 1);
        let window = &windows[0];
        assert_eq!(window.kind, Kind::Credits);
        assert!((window.used_fraction - 86_166.0 / 1_600_000_000.0).abs() < 1e-12);
        assert_eq!(window.resets_at, None);
        assert!(!window.reports_length);
        assert!(!window.is_exhausted);
        let expiry = window.next_expiry.as_ref().unwrap();
        assert_eq!(expiry.amount, 1_599_913_834.0);
        assert_eq!(expiry.at, at(1_791_187_256));
    }

    // StepFunParsingTests.tokenPlanWithTopUp
    #[test]
    fn token_plan_with_top_up() {
        let snapshot = parse(TOKEN_PLAN_TOPUP.as_bytes()).unwrap();
        let windows = windows(&snapshot, now(), day);
        assert_eq!(windows.len(), 1);
        let window = &windows[0];
        assert_eq!(window.used_fraction, 0.45);
        assert_eq!(window.resets_at, Some(at(1_790_582_456)));
        let expiry = window.next_expiry.as_ref().unwrap();
        assert_eq!(expiry.amount, 40_000_000.0);
        assert_eq!(expiry.at, at(1_791_187_256));
    }

    // StepFunParsingTests.zeroedReplyIsNoPlan
    #[test]
    fn zeroed_reply_is_no_plan() {
        let empty = r#"{"status":1,"five_hour_usage_left_rate":0,"five_hour_usage_reset_time":"0","weekly_usage_left_rate":0,"weekly_usage_reset_time":"0","plan_credit_rate_limit":{"subscription_credit_left_rate":0,"topup_credit_left_rate":0,"credit_buckets":[]}}"#;
        assert_eq!(parse(empty.as_bytes()), Err(Failure::NoPlan));
    }

    // StepFunParsingTests.codingPlan
    #[test]
    fn coding_plan() {
        let snapshot = parse(CODING_PLAN.as_bytes()).unwrap();
        let windows = windows(&snapshot, now(), day);
        let kinds: Vec<Kind> = windows.iter().map(|window| window.kind).collect();
        assert_eq!(kinds, [Kind::FiveHour, Kind::Weekly]);
        assert_eq!(windows[0].used_fraction, 0.25);
        assert_eq!(windows[0].resets_at, Some(at(1_790_250_000)));
        assert!(windows[0].reports_length);
        assert_eq!(windows[1].used_fraction, 0.0);
        assert_eq!(windows[1].resets_at, Some(at(1_790_640_000)));
    }

    // StepFunParsingTests.refusalInsideSuccess
    #[test]
    fn refusal_inside_success() {
        assert_eq!(
            parse(br#"{"status":0,"desc":"auth failed: token is invalid"}"#),
            Err(Failure::SessionExpired)
        );
        assert_eq!(
            parse(br#"{"status":0,"desc":"busy"}"#),
            Err(Failure::UnreadableReply)
        );
        assert_eq!(parse(b"<html>"), Err(Failure::UnreadableReply));
    }

    // StepFunParsingTests.planName
    #[test]
    fn plan_name_from_status() {
        assert_eq!(plan_name(PLAN_STATUS.as_bytes()).as_deref(), Some("Plus"));
        assert_eq!(plan_name(br#"{"status":0}"#), None);
    }

    // StepFunParsingTests.sitesStayApart
    #[test]
    fn sites_stay_apart() {
        assert_eq!(
            StepFunSite::China.endpoint("QueryStepPlanRateLimit"),
            "https://platform.stepfun.com/api/step.openapi.devcenter.Dashboard/QueryStepPlanRateLimit"
        );
        assert_eq!(StepFunSite::International.host(), "platform.stepfun.ai");
    }
}

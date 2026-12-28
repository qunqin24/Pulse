use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, TimeDelta, Utc};
use pulse_model::{
    AccountKey, Amounts, Attempt, Expiry, Instant, Kind, ProviderId, ProviderUsage, State,
    Unavailability, UsageRoute, UsageSource, UsageWindow,
};
use pulse_platform::Files;
use pulse_platform::Request;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

pub struct WorkBuddy;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::WorkBuddy,
    display_name: "WorkBuddy",
    billing: Billing::Subscription,
    icon_resource: "workbuddy",
    credential: Credential::SessionCookie {
        host: "workbuddy.cn",
        cookies: &["(whole session)"],
    },
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::DesktopApp,
        UsageSource::BrowserSession,
    ],
    sites: &[],
    setup_slug: "workbuddy",
    discovery_paths: &[".workbuddy"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: true,
    asks_its_app: true,
    formats_unit_balance: false,
};

const ORIGIN: &str = "https://www.workbuddy.cn";
const SUMMARY_PATH: &str = "/billing/meter/get-user-resource-summary";
const ENTERPRISE_PATH: &str = "/v2/billing/meter/get-enterprise-user-usage";
const PAID_PATH: &str = "/billing/meter/get-user-resource-paid-packages";
const FREE_PATH: &str = "/billing/meter/get-user-resource-free-packages";
const PAYMENT_PLAN_PAGE_SIZE: i64 = 100;
const MAX_PAGES: i64 = 10;
const REWARD_PACKAGE_CODE: &str = "TCACA_code_007_nzdH5h4Nl0";
const PAID_CODES: [&str; 10] = [
    "TCACA_code_002_AkiJS3ZHF5",
    "TCACA_code_005_maRGyrHhw1",
    "TCACA_code_003_FAnt7lcmRT",
    "TCACA_code_023_4xbGhMrE6q",
    "TCACA_code_026_BaESVICNoi",
    "TCACA_code_027_0FCGVA6vSa",
    "TCACA_code_043_6oIkxT7Z0S",
    "TCACA_code_009_0XmEQc2xOf",
    "TCACA_code_038_OhvqZtiPKr",
    "TCACA_code_036_lupO5WgNdG",
];
const FREE_CODES: [&str; 11] = [
    "TCACA_code_001_PqouKr6QWV",
    "TCACA_code_008_cfWoLwvjU4",
    "TCACA_code_035_ArVxJcGDsm",
    "TCACA_code_006_DbXS0lrypC",
    "TCACA_code_039_KRcQj7wUat",
    "TCACA_code_040_mi9rCYg46x",
    "TCACA_code_007_nzdH5h4Nl0",
    "TCACA_code_028_NtpWi0jzXs",
    "TCACA_code_037_WxOD3MpI2o",
    "TCACA_code_029_6wCGEWquYy",
    "TCACA_code_030_BjSt89qTvr",
];
const ANALYTICS: [&str; 21] = [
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

fn is_space(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
            ))
}

fn trim_spaces(value: &str) -> &str {
    value.trim_matches(is_space)
}

/// QoderCookie.normalize, the whole-session cookie filter.
fn normalize_session(input: &str) -> Option<String> {
    if !input.chars().all(|c| (32..=126).contains(&(c as u32))) {
        return None;
    }
    let mut header = trim_spaces(input);
    if header.len() >= 7 && header[..7].eq_ignore_ascii_case("cookie:") {
        header = trim_spaces(&header[7..]);
    }
    if header.is_empty() || header.len() > 32_768 {
        return None;
    }
    let mut kept: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for pair in header.split(';') {
        let mut parts = pair.splitn(2, '=');
        let name_part = parts.next().unwrap_or("");
        let Some(value_part) = parts.next() else {
            continue;
        };
        let name = trim_spaces(name_part);
        let value = trim_spaces(value_part);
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
    (!kept.is_empty()).then(|| kept.join("; "))
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportedCookie {
    name: String,
    value: String,
    domain: String,
    host_only: bool,
    path: String,
    secure: bool,
}
#[derive(Clone, Deserialize)]
struct ImportedSession {
    #[serde(rename = "pulseSession")]
    pulse_session: u32,
    #[serde(rename = "browser")]
    _browser: Option<String>,
    cookies: Vec<ImportedCookie>,
}
impl ImportedSession {
    fn decode(saved: &str) -> Option<Self> {
        if !saved.trim().starts_with('{') {
            return None;
        }
        let session: Self = serde_json::from_str(saved.trim()).ok()?;
        (session.pulse_session == 1).then_some(session)
    }
    fn header(&self, url: &str) -> Option<String> {
        let parsed = url::Url::parse(url).ok()?;
        let host = parsed.host_str()?.to_lowercase();
        let scheme = parsed.scheme().to_lowercase();
        let request_path = parsed.path();
        let mut sent: Vec<(usize, usize, String)> = self
            .cookies
            .iter()
            .enumerate()
            .filter(|(_, cookie)| cookie.is_sent(&host, &scheme, request_path))
            .map(|(index, cookie)| {
                (
                    cookie.path.chars().count(),
                    index,
                    format!("{}={}", cookie.name, cookie.value),
                )
            })
            .collect();
        sent.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let joined: Vec<String> = sent.into_iter().map(|(_, _, s)| s).collect();
        (!joined.is_empty()).then(|| joined.join("; "))
    }
}
impl ImportedCookie {
    fn is_sent(&self, host: &str, scheme: &str, request_path: &str) -> bool {
        if host.is_empty() || (self.secure && scheme != "https") {
            return false;
        }
        domain_matches(host, &self.domain, self.host_only) && path_matches(request_path, &self.path)
    }
}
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
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()));
    !is_address
}
fn path_matches(request_path: &str, cookie_path: &str) -> bool {
    let request = if request_path.is_empty() {
        "/"
    } else {
        request_path
    };
    if request == cookie_path {
        return true;
    }
    let Some(rest) = request.strip_prefix(cookie_path) else {
        return false;
    };
    cookie_path.ends_with('/') || rest.starts_with('/')
}

#[derive(Clone)]
struct WorkBuddyCredential {
    cookie: String,
    user_agent: Option<String>,
    session: Option<ImportedSession>,
}
impl WorkBuddyCredential {
    fn cookie_for(&self, path: &str) -> Option<String> {
        match &self.session {
            None => (!self.cookie.is_empty()).then(|| self.cookie.clone()),
            Some(session) => {
                let url = format!("{ORIGIN}{path}");
                session
                    .header(&url)
                    .and_then(|header| normalize_session(&header))
            }
        }
    }
}

fn credential_from(saved: &str) -> Option<WorkBuddyCredential> {
    if saved.trim().starts_with('{') {
        let session = ImportedSession::decode(saved)?;
        let credential = WorkBuddyCredential {
            cookie: String::new(),
            user_agent: None,
            session: Some(session),
        };
        let cookie = credential.cookie_for(SUMMARY_PATH)?;
        return Some(WorkBuddyCredential {
            cookie,
            user_agent: None,
            session: credential.session,
        });
    }
    let lower = saved.to_ascii_lowercase();
    let (cookie_part, user_agent) = if let Some(marker) = lower.find("user-agent:") {
        let value = saved[marker + "user-agent:".len()..].trim_matches(char::is_whitespace);
        let agent = (!value.is_empty() && value.chars().all(|c| (32..=126).contains(&(c as u32))))
            .then(|| value.to_owned());
        (&saved[..marker], agent)
    } else {
        (saved, None)
    };
    let cookie = cookie_part.trim_matches(char::is_whitespace);
    if cookie.is_empty() {
        return None;
    }
    let kept = normalize_session(cookie)?;
    Some(WorkBuddyCredential {
        cookie: kept,
        user_agent,
        session: None,
    })
}

fn is_plain_number(text: &str) -> bool {
    let mut parts = text.split('.');
    let whole = parts.next().unwrap_or("");
    let first_ok = !whole.is_empty() && whole.bytes().all(|b| b.is_ascii_digit());
    match parts.next() {
        None => first_ok,
        Some(frac) => {
            first_ok
                && !frac.is_empty()
                && frac.bytes().all(|b| b.is_ascii_digit())
                && parts.next().is_none()
        }
    }
}

fn amount(value: Option<&Value>) -> Option<f64> {
    let number = match value? {
        Value::String(text) => {
            let trimmed = trim_spaces(text);
            if is_plain_number(trimmed) {
                trimmed.parse::<f64>().ok()
            } else {
                None
            }
        }
        Value::Number(number) => number.as_f64(),
        _ => None,
    };
    number.filter(|n| n.is_finite() && *n >= 0.0)
}

fn cycle_end(text: Option<&str>) -> Option<Instant> {
    let text = trim_spaces(text?);
    let naive = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").ok()?;
    let utc = DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc);
    Some(utc - TimeDelta::hours(8) + TimeDelta::seconds(1))
}

fn answer(data: &[u8]) -> Result<Value, Unavailability> {
    let root: Value = serde_json::from_slice(data).map_err(|_| Unavailability::UnreadableReply)?;
    let Some(object) = root.as_object() else {
        return Err(Unavailability::UnreadableReply);
    };
    let code = match object.get("code") {
        Some(Value::Number(number)) => number.as_f64().map(|n| n.trunc() as i64),
        _ => None,
    };
    if code != Some(0) {
        return Err(Unavailability::ServerError);
    }
    match object.get("data") {
        Some(Value::Object(inner)) => Ok(Value::Object(inner.clone())),
        _ => Err(Unavailability::UnreadableReply),
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Summary {
    total: f64,
    remaining: f64,
    rewards: Option<(f64, f64)>,
    plan: Option<String>,
}
impl Summary {
    fn read(data: &Value) -> Option<Self> {
        let object = data.as_object()?;
        let packages = object.get("Packages")?.as_array()?;
        let (mut total, mut remaining) = (0.0, 0.0);
        for package in packages {
            let Some(package) = package.as_object() else {
                continue;
            };
            if package.get("CapacityUnit").and_then(Value::as_str) != Some("credits") {
                continue;
            }
            let size = amount(package.get("CycleTotalCapacity"))?;
            let left = amount(package.get("CycleRemainCapacity"))?;
            total += size;
            remaining += left;
        }
        let (mut reward_total, mut reward_remaining) = (0.0, 0.0);
        if let Some(groups) = object.get("CreditGroups").and_then(Value::as_array) {
            for group in groups {
                let Some(group) = group.as_object() else {
                    continue;
                };
                if group.get("Kind").and_then(Value::as_str) != Some("benefit")
                    || group.get("CapacityUnit").and_then(Value::as_str) != Some("credits")
                {
                    continue;
                }
                let (Some(size), Some(left)) = (
                    amount(group.get("CycleTotalCapacity")),
                    amount(group.get("CycleRemainCapacity")),
                ) else {
                    continue;
                };
                reward_total += size;
                reward_remaining += left;
            }
        }
        let plan = object
            .get("SubscriptionPackageName")
            .and_then(Value::as_str)
            .map(trim_spaces)
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        Some(Self {
            total,
            remaining,
            rewards: (reward_total > 0.0).then_some((reward_total, reward_remaining)),
            plan,
        })
    }
}

#[derive(Clone, Debug)]
struct Grant {
    package_code: Option<String>,
    ends_at: Option<Instant>,
    remaining: Option<f64>,
}
impl Grant {
    fn page(data: &Value) -> Option<(Vec<Grant>, i64, Option<i64>)> {
        let object = data.as_object()?;
        let accounts = object.get("Accounts")?.as_array()?;
        let mut grants = Vec::new();
        for item in accounts {
            let Some(account) = item.as_object() else {
                continue;
            };
            if account.get("CapacityUnit").and_then(Value::as_str) != Some("credits") {
                continue;
            }
            grants.push(Grant {
                package_code: account
                    .get("PackageCode")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                ends_at: cycle_end(account.get("CycleEndTime").and_then(Value::as_str)),
                remaining: amount(account.get("CycleCapacityRemain")),
            });
        }
        let total = match object.get("TotalCount") {
            Some(Value::Number(number)) => number.as_f64().and_then(|count| {
                (count.is_finite() && count >= 0.0 && count == count.round())
                    .then_some(count as i64)
            }),
            _ => None,
        };
        Some((grants, accounts.len() as i64, total))
    }
}

fn reset(grants: &[Grant], now: Instant) -> Option<Instant> {
    grants
        .iter()
        .filter_map(|grant| grant.ends_at)
        .filter(|at| *at > now)
        .min()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaidCycle {
    Unknown,
    None,
    Resets(Instant),
}
impl PaidCycle {
    fn new(grants: Option<&Vec<Grant>>, now: Instant) -> Self {
        let Some(grants) = grants else {
            return Self::Unknown;
        };
        if grants.iter().any(|grant| grant.ends_at.is_none()) {
            return Self::Unknown;
        }
        match reset(grants, now) {
            Some(at) => Self::Resets(at),
            None => Self::None,
        }
    }
}

fn window(
    id: &str,
    kind: Kind,
    total: f64,
    remaining: f64,
    resets_at: Option<Instant>,
    exhausts: bool,
) -> UsageWindow {
    let used = (total - remaining).max(0.0);
    let mut window = UsageWindow::new(id, kind, used / total, 30 * 86_400, resets_at);
    window.reports_length = false;
    window.is_exhausted = exhausts && remaining <= 0.0;
    window.reports_exhaustion = true;
    window.amounts = Some(Amounts {
        used,
        remaining: Some(remaining),
        limit: total,
        currency: None,
    });
    window
}

fn reading_summary(
    figures: &Summary,
    reset_at: Option<Instant>,
    reward_grants: &[Grant],
    account: AccountKey,
    now: Instant,
    day: impl Fn(Instant) -> chrono::NaiveDate,
) -> ProviderUsage {
    let mut windows = Vec::new();
    if figures.total > 0.0 {
        windows.push(window(
            "workbuddy.credits",
            Kind::Credits,
            figures.total,
            figures.remaining,
            reset_at,
            true,
        ));
    }
    if let Some((reward_total, reward_remaining)) = figures.rewards {
        let mut part = window(
            "workbuddy.rewards",
            Kind::RewardCredits,
            reward_total,
            reward_remaining,
            None,
            false,
        );
        let lapsing: Vec<(f64, Instant)> = reward_grants
            .iter()
            .filter_map(|grant| {
                if grant.package_code.as_deref() != Some(REWARD_PACKAGE_CODE) {
                    return None;
                }
                let at = grant.ends_at?;
                let left = grant.remaining?;
                (left > 0.0).then_some((left, at))
            })
            .collect();
        part.next_expiry = Expiry::soonest(&lapsing, now, day);
        windows.push(part);
    }
    if windows.is_empty() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = figures.plan.clone();
    usage
}

fn make_request(url: String, path: &str) -> Request {
    let mut request = Request::get(url);
    request.method = "POST".into();
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request.headers.insert("Origin".into(), ORIGIN.into());
    request
        .headers
        .insert("Referer".into(), format!("{ORIGIN}/profile/plans-usage"));
    let _ = path;
    request
}

async fn post(
    ctx: &FetchContext<'_>,
    path: &str,
    body: Value,
    credential: &WorkBuddyCredential,
    user_agent: Option<&str>,
) -> Result<Value, Unavailability> {
    if ctx.source == UsageSource::DesktopApp {
        let mut request = Request::get(format!("pulse-workbuddy://desktop{path}"));
        request.method = "POST".into();
        request.body =
            Some(serde_json::to_vec(&body).map_err(|_| Unavailability::UnreadableReply)?);
        let reply = ctx.env.http.send(request).await?;
        return match reply.status {
            200 => answer(&reply.body),
            401 => Err(Unavailability::LocalLoginMissing),
            404 => Err(Unavailability::LocalAppNotRunning),
            _ => Err(serde_json::from_value(Value::String(
                String::from_utf8_lossy(&reply.body).into(),
            ))
            .unwrap_or(Unavailability::Unreachable)),
        };
    }
    let Some(cookie) = credential.cookie_for(path) else {
        return Err(Unavailability::SessionMissing);
    };
    let mut request = make_request(format!("{ORIGIN}{path}"), path);
    request.headers.insert("Cookie".into(), cookie);
    request.body = Some(serde_json::to_vec(&body).map_err(|_| Unavailability::UnreadableReply)?);
    if let Some(agent) = user_agent {
        request.headers.insert("User-Agent".into(), agent.into());
    }
    let reply = ctx
        .env
        .http
        .send(request)
        .await
        .map_err(|_| Unavailability::Unreachable)?;
    let data = profile_http::classify(reply, Unavailability::SessionExpired)?;
    answer(&data)
}

async fn listing(
    path: &str,
    codes: &[&str],
    ctx: &FetchContext<'_>,
    credential: &WorkBuddyCredential,
    user_agent: Option<&str>,
) -> Option<Vec<Grant>> {
    let mut grants = Vec::new();
    let mut listed = 0i64;
    for page in 1..=MAX_PAGES {
        let body = json!({
            "PageNumber": page,
            "PageSize": PAYMENT_PLAN_PAGE_SIZE,
            "PackageCodes": codes,
            "Status": [0, 3],
        });
        let data = post(ctx, path, body, credential, user_agent).await.ok()?;
        let (page_grants, page_listed, total) = Grant::page(&data)?;
        grants.extend(page_grants);
        listed += page_listed;
        if let Some(total) = total {
            if listed >= total {
                return Some(grants);
            }
            if page_listed == 0 {
                return None;
            }
        } else if page_listed < PAYMENT_PLAN_PAGE_SIZE {
            return Some(grants);
        }
    }
    None
}

async fn reading_after_summary(
    figures: &Summary,
    ctx: &FetchContext<'_>,
    credential: &WorkBuddyCredential,
    user_agent: Option<&str>,
    now: Instant,
) -> ProviderUsage {
    let paid = listing(PAID_PATH, &PAID_CODES, ctx, credential, user_agent).await;
    let paid_cycle = PaidCycle::new(paid.as_ref(), now);
    let free = if paid_cycle == PaidCycle::None || figures.rewards.is_some() {
        listing(FREE_PATH, &FREE_CODES, ctx, credential, user_agent).await
    } else {
        None
    };
    let allowance_reset = match paid_cycle {
        PaidCycle::Resets(at) => Some(at),
        PaidCycle::None => free.as_ref().and_then(|grants| {
            let non_rewards: Vec<Grant> = grants
                .iter()
                .filter(|grant| grant.package_code.as_deref() != Some(REWARD_PACKAGE_CODE))
                .cloned()
                .collect();
            reset(&non_rewards, now)
        }),
        PaidCycle::Unknown => None,
    };
    let reward_grants = free.unwrap_or_default();
    reading_summary(
        figures,
        allowance_reset,
        &reward_grants,
        ctx.account.clone(),
        now,
        |at| ctx.env.clock.local_day(at),
    )
}

async fn fetch_with_session(
    ctx: &FetchContext<'_>,
    credential: &WorkBuddyCredential,
) -> ProviderUsage {
    let found: Vec<String> = ctx
        .settings
        .get("userAgents")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let agents: Vec<Option<String>> = match credential.user_agent.as_ref() {
        Some(pasted) => vec![Some(pasted.clone())],
        None if found.is_empty() => vec![None],
        None => found.into_iter().map(Some).collect(),
    };
    let mut summary: Option<Value> = None;
    let mut agent: Option<String> = None;
    for candidate in agents {
        match post(
            ctx,
            SUMMARY_PATH,
            json!({}),
            credential,
            candidate.as_deref(),
        )
        .await
        {
            Ok(data) => {
                summary = Some(data);
                agent = candidate;
                break;
            }
            Err(Unavailability::SessionExpired) => continue,
            Err(reason) => return ProviderUsage::unavailable(ctx.account.clone(), reason),
        }
    }
    let Some(summary) = summary else {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::SessionExpired);
    };
    let Some(figures) = Summary::read(&summary) else {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::UnreadableReply);
    };
    reading_after_summary(
        &figures,
        ctx,
        credential,
        agent.as_deref(),
        ctx.env.clock.now(),
    )
    .await
}

fn recording(mut usage: ProviderUsage, route: UsageRoute, earlier: Vec<Attempt>) -> ProviderUsage {
    if usage.reports_something() {
        usage.origin = Some(route);
    }
    usage.attempts = earlier;
    usage.attempts.push(Attempt {
        route,
        state: usage.state,
        discarded_for_account_mismatch: false,
    });
    usage
}

#[derive(Clone, Debug, PartialEq)]
struct Enterprise {
    limit: Option<f64>,
    used: f64,
    cycle_end: Option<Instant>,
}
impl Enterprise {
    fn read(data: &Value) -> Option<Self> {
        let object = data.as_object()?;
        let field =
            |names: &[&str]| -> Option<&Value> { names.iter().find_map(|name| object.get(*name)) };
        let raw_limit = match field(&["limitNum", "limit_num"]) {
            Some(Value::String(text)) => text.trim_matches(is_space).parse::<f64>().ok(),
            Some(Value::Number(number)) => number.as_f64(),
            _ => None,
        }?;
        if !raw_limit.is_finite() {
            return None;
        }
        let used_field = field(&["credit", "used_num"]);
        let used = amount(used_field);
        if let Some(value) = used_field {
            if !value.is_null() && used.is_none() {
                return None;
            }
        }
        Some(Self {
            limit: (raw_limit >= 0.0).then_some(raw_limit),
            used: used.unwrap_or(0.0),
            cycle_end: cycle_end(
                field(&["cycleEndTime", "cycle_end_time"]).and_then(Value::as_str),
            ),
        })
    }
}

fn reading_enterprise(figures: &Enterprise, account: AccountKey, now: Instant) -> ProviderUsage {
    let Some(limit) = figures.limit.filter(|limit| *limit > 0.0) else {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    };
    let remaining = (limit - figures.used).max(0.0);
    let mut allowance = window(
        "workbuddy.enterprise",
        Kind::Credits,
        limit,
        remaining,
        figures.cycle_end.filter(|at| *at > now),
        true,
    );
    allowance.amounts = Some(Amounts {
        used: figures.used,
        remaining: Some(remaining),
        limit,
        currency: None,
    });
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = vec![allowance];
    usage
}

fn is_enterprise(files: &dyn Files, home: &Path) -> bool {
    let login = home.join(
        "Library/Application Support/CodeBuddyExtension/Data/Public/auth/workbuddy-desktop.info",
    );
    let marker = login.with_file_name("workbuddy-desktop.info.logged-out");
    if files.exists(&marker) {
        return false;
    }
    let Some(data) = files.read(&login) else {
        return false;
    };
    if data.is_empty() || data.len() > 4 << 20 {
        return false;
    }
    let Ok(value) = serde_json::from_slice::<Value>(&data) else {
        return false;
    };
    let Some(account) = value.get("account").and_then(Value::as_object) else {
        return false;
    };
    match account.get("enterpriseId") {
        Some(Value::String(id)) => !trim_spaces(id).is_empty(),
        Some(Value::Number(_)) => true,
        _ => false,
    }
}

async fn desktop(ctx: &FetchContext<'_>) -> Result<ProviderUsage, Unavailability> {
    if ctx.settings.get("connected").and_then(Value::as_bool) != Some(true) {
        return Err(Unavailability::LocalAppNotRunning);
    }
    let credential = WorkBuddyCredential {
        cookie: String::new(),
        user_agent: None,
        session: None,
    };
    let now = ctx.env.clock.now();
    let team = async {
        let reply = post(ctx, ENTERPRISE_PATH, json!({}), &credential, None).await?;
        let figures = Enterprise::read(&reply).ok_or(Unavailability::UnreadableReply)?;
        Ok(reading_enterprise(&figures, ctx.account.clone(), now))
    };
    if is_enterprise(ctx.env.files.as_ref(), ctx.env.paths.home()) {
        return team.await;
    }
    let reply = post(ctx, SUMMARY_PATH, json!({}), &credential, None).await?;
    let figures = Summary::read(&reply).ok_or(Unavailability::UnreadableReply)?;
    if figures.total <= 0. && figures.rewards.is_none() {
        if let Ok(usage) = team.await {
            return Ok(usage);
        }
    }
    Ok(reading_after_summary(&figures, ctx, &credential, None, now).await)
}

#[async_trait]
impl UsageProvider for WorkBuddy {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        match ctx.source {
            UsageSource::BrowserSession => {
                let Some(credential) = ctx.trimmed_credential().and_then(credential_from) else {
                    let usage =
                        ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
                    return recording(usage, UsageRoute::WebSession, Vec::new());
                };
                let usage = fetch_with_session(&ctx, &credential).await;
                recording(usage, UsageRoute::WebSession, Vec::new())
            }
            UsageSource::DesktopApp => {
                let usage = desktop(&ctx)
                    .await
                    .unwrap_or_else(|reason| ProviderUsage::unavailable(ctx.account, reason));
                recording(usage, UsageRoute::DesktopSession, Vec::new())
            }
            _ => {
                let Some(credential) = ctx.trimmed_credential().and_then(credential_from) else {
                    return ProviderUsage::unavailable(ctx.account, Unavailability::LocalAppClosed);
                };
                let usage = fetch_with_session(&ctx, &credential).await;
                recording(usage, UsageRoute::WebSession, Vec::new())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::MemoryFiles;
    use serde_json::{Map, json};

    fn parse_date(text: Option<&str>) -> Option<Instant> {
        let text = text.filter(|s| !s.is_empty())?;
        chrono::DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|d| d.to_utc())
    }
    fn now() -> Instant {
        parse_date(Some("2026-11-26T00:00:00.000Z")).expect("date")
    }
    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::WorkBuddy)
    }
    fn cst(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Instant {
        let date = chrono::NaiveDate::from_ymd_opt(year, month, day)
            .and_then(|d| d.and_hms_opt(hour, minute, second))
            .expect("date");
        DateTime::<Utc>::from_naive_utc_and_offset(date, Utc) - TimeDelta::hours(8)
            + TimeDelta::seconds(1)
    }

    // WorkBuddyTests.freeReset
    #[test]
    fn grant_page_and_reset() {
        let data = json!({"Accounts":[
            {"PackageCode":"TCACA_code_007_nzdH5h4Nl0","CapacityUnit":"credits","CycleEndTime":"2026-11-27 08:00:00","CycleCapacityRemain":"5"},
            {"PackageCode":"TCACA_code_008_cfWoLwvjU4","CapacityUnit":"credits","CycleEndTime":"2026-11-30 23:59:59"},
            {"PackageCode":"TCACA_code_008_cfWoLwvjU4","CapacityUnit":"requests","CycleEndTime":"2026-11-28 23:59:59"},
            {"PackageCode":"TCACA_code_008_cfWoLwvjU4","CapacityUnit":"credits","CycleEndTime":"2026-11-30"}
        ]});
        let (grants, _, _) = Grant::page(&data).expect("page");
        assert_eq!(grants.len(), 3);
        assert_eq!(
            grants.iter().map(|g| g.ends_at).collect::<Vec<_>>(),
            vec![
                Some(cst(2026, 11, 27, 8, 0, 0)),
                Some(cst(2026, 11, 30, 23, 59, 59)),
                None
            ]
        );
    }

    // WorkBuddyTests.unreadableSummary, WorkBuddyTests.noAllowance
    #[test]
    fn summary_reading() {
        for json in [
            "{}",
            r#"{"Packages":{}}"#,
            r#"{"Packages":[{"CycleTotalCapacity":"500","CycleRemainCapacity":"-1","CapacityUnit":"credits"}]}"#,
            r#"{"Packages":[{"CycleTotalCapacity":"5e2","CycleRemainCapacity":"1","CapacityUnit":"credits"}]}"#,
        ] {
            let value: Value = serde_json::from_str(json).expect("json");
            assert!(Summary::read(&value).is_none());
        }
        let empty: Value = serde_json::from_str(
            r#"{"Packages":[{"CycleTotalCapacity":"0","CycleRemainCapacity":"0","CapacityUnit":"credits"}]}"#,
        )
        .expect("json");
        let empty = Summary::read(&empty).expect("summary");
        let usage = reading_summary(&empty, None, &[], account(), now(), |at| at.date_naive());
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
        let odd: Value = serde_json::from_str(
            r#"{"Packages":[{"CycleTotalCapacity":500,"CycleRemainCapacity":"0","CapacityUnit":"credits"}],
             "CreditGroups":[{"Kind":"benefit","CapacityUnit":"credits","CycleTotalCapacity":"many"}]}"#,
        )
        .expect("json");
        let odd = Summary::read(&odd).expect("summary");
        let usage = reading_summary(&odd, None, &[], account(), now(), |at| at.date_naive());
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.id.as_str())
                .collect::<Vec<_>>(),
            vec!["workbuddy.credits"]
        );
        assert!(usage.windows[0].is_exhausted);
    }

    // WorkBuddyTests.credential
    #[test]
    fn credential_parsing() {
        let whole = normalize_session("_ga=1; sid=abc; Hm_lvt_x=2; theme=dark");
        assert_eq!(whole.as_deref(), Some("sid=abc; theme=dark"));
        assert_eq!(normalize_session("_ga=1; _gid=2"), None);
        let pasted = credential_from("Cookie: sid=abc; _ga=1\r\nuser-agent: Mozilla/5.0 (X)")
            .expect("credential");
        assert_eq!(pasted.cookie, "sid=abc");
        assert_eq!(pasted.user_agent.as_deref(), Some("Mozilla/5.0 (X)"));
        assert_eq!(credential_from("sid=abc").and_then(|c| c.user_agent), None);
        assert_eq!(
            credential_from("sid=abc User-Agent: Mozilla\u{7}").and_then(|c| c.user_agent),
            None
        );
        let same_line = credential_from("sid=abc User-Agent: Mozilla/5.0 (X)").expect("credential");
        assert_eq!(same_line.cookie, "sid=abc");
        assert_eq!(same_line.user_agent.as_deref(), Some("Mozilla/5.0 (X)"));
    }

    // WorkBuddyTests.importedSession, WorkBuddyTests.importedBrowser
    #[test]
    fn imported_session_scope() {
        let session = ImportedSession {
            pulse_session: 1,
            _browser: Some("chrome".into()),
            cookies: vec![
                ImportedCookie {
                    name: "scenario".into(),
                    value: "expired".into(),
                    domain: "console.workbuddy.cn".into(),
                    host_only: false,
                    path: "/".into(),
                    secure: true,
                },
                ImportedCookie {
                    name: "scenario".into(),
                    value: "ok".into(),
                    domain: "workbuddy.cn".into(),
                    host_only: false,
                    path: "/".into(),
                    secure: true,
                },
                ImportedCookie {
                    name: "sid".into(),
                    value: "abc".into(),
                    domain: "www.workbuddy.cn".into(),
                    host_only: true,
                    path: "/billing".into(),
                    secure: true,
                },
                ImportedCookie {
                    name: "leak".into(),
                    value: "1".into(),
                    domain: "api.workbuddy.cn".into(),
                    host_only: true,
                    path: "/".into(),
                    secure: true,
                },
                ImportedCookie {
                    name: "page".into(),
                    value: "1".into(),
                    domain: "www.workbuddy.cn".into(),
                    host_only: true,
                    path: "/profile".into(),
                    secure: true,
                },
                ImportedCookie {
                    name: "_ga".into(),
                    value: "1".into(),
                    domain: "workbuddy.cn".into(),
                    host_only: false,
                    path: "/".into(),
                    secure: false,
                },
            ],
        };
        let header = session
            .header("https://www.workbuddy.cn/billing/meter/get-user-resource-summary")
            .and_then(|h| normalize_session(&h));
        assert_eq!(header.as_deref(), Some("sid=abc; scenario=ok"));
    }

    // WorkBuddyTests.enterpriseReply
    #[test]
    fn enterprise_reply() {
        let read = |json: &str| Enterprise::read(&serde_json::from_str(json).expect("json"));
        let figures =
            read(r#"{"credit":325.35,"limitNum":1000,"cycleEndTime":"2026-11-30 23:59:59"}"#)
                .expect("enterprise");
        assert_eq!(figures.limit, Some(1000.0));
        assert_eq!(figures.used, 325.35);
        assert_eq!(figures.cycle_end, cycle_end(Some("2026-11-30 23:59:59")));
        assert_eq!(
            read(r#"{"used_num":"10","limit_num":"50"}"#),
            Some(Enterprise {
                limit: Some(50.0),
                used: 10.0,
                cycle_end: None
            })
        );
        assert_eq!(read(r#"{"limitNum":200}"#).map(|e| e.used), Some(0.0));
        assert_eq!(read(r#"{"credit":true,"limitNum":200}"#), None);
        assert_eq!(read(r#"{"credit":5}"#), None);
        assert_eq!(read(r#"{"credit":5,"limitNum":"lots"}"#), None);
        let unlimited = read(r#"{"credit":5,"limitNum":-1}"#).expect("unlimited");
        assert_eq!(unlimited.limit, None);
        assert_eq!(
            reading_enterprise(&unlimited, account(), now()).state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
        let over = reading_enterprise(
            &Enterprise {
                limit: Some(100.0),
                used: 120.0,
                cycle_end: None,
            },
            account(),
            now(),
        );
        assert!(over.windows[0].is_exhausted);
        let amounts = over.windows[0].amounts.as_ref().expect("amounts");
        assert_eq!(amounts.used, 120.0);
        assert_eq!(amounts.remaining, Some(0.0));
        assert_eq!(amounts.limit, 100.0);
    }

    // WorkBuddyTests.loginFile
    #[test]
    fn login_file_enterprise() {
        let home = Path::new("/home/user");
        let login = home.join("Library/Application Support/CodeBuddyExtension/Data/Public/auth/workbuddy-desktop.info");
        let mut files = MemoryFiles::default();
        assert!(!is_enterprise(&files, home));
        let write = |files: &mut MemoryFiles, json: &str| {
            files
                .0
                .insert(login.clone(), (json.as_bytes().to_vec(), now()));
        };
        write(
            &mut files,
            r#"{"account":{"uid":"u1","enterpriseId":"ent-1"},"auth":"sealed"}"#,
        );
        assert!(is_enterprise(&files, home));
        write(
            &mut files,
            r#"{"account":{"uid":"u1","enterpriseId":"  "},"auth":"sealed"}"#,
        );
        assert!(!is_enterprise(&files, home));
        write(&mut files, r#"{"account":{"uid":"u1"},"auth":"sealed"}"#);
        assert!(!is_enterprise(&files, home));
        write(&mut files, r#"{"enterpriseId":"ent-1"}"#);
        assert!(!is_enterprise(&files, home));
        write(&mut files, r#"{"account":{"enterpriseId":"ent-1"}}"#);
        let marker = login.with_file_name("workbuddy-desktop.info.logged-out");
        files.0.insert(marker.clone(), (Vec::new(), now()));
        assert!(!is_enterprise(&files, home));
        files.0.remove(&marker);
        assert!(is_enterprise(&files, home));
    }

    // WorkBuddyTests.amounts
    #[test]
    fn amounts() {
        for (text, expected) in [
            ("500", Some(500.0)),
            (" 12.5 ", Some(12.5)),
            ("-1", None),
            ("1e3", None),
            ("", None),
        ] {
            let value = json!(text);
            assert_eq!(amount(Some(&value)), expected);
        }
        assert_eq!(amount(Some(&json!(true))), None);
        assert_eq!(amount(Some(&json!(7))), Some(7.0));
    }

    // WorkBuddyTests.reading, WorkBuddyTests.listingsFail, WorkBuddyTests.paidListingFails
    #[test]
    fn fixture_reading() {
        let summary_full: Value = serde_json::from_slice(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/workbuddy-summary.json"
        ))
        .expect("summary");
        let summary_data = summary_full.get("data").cloned().expect("data");
        let summary = Summary::read(&summary_data).expect("figures");
        let paid_full: Value = serde_json::from_slice(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/workbuddy-paid-packages.json"
        ))
        .expect("paid");
        let paid_data = paid_full.get("data").cloned().expect("data");
        let paid = Grant::page(&paid_data).map(|(g, _, _)| g).expect("paid");
        let free_full: Value = serde_json::from_slice(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/workbuddy-free-packages.json"
        ))
        .expect("free");
        let free_data = free_full.get("data").cloned().expect("data");
        let free = Grant::page(&free_data).map(|(g, _, _)| g).expect("free");
        let reset_at = reset(&paid, now());
        let usage = reading_summary(&summary, reset_at, &free, account(), now(), |at| {
            at.date_naive()
        });
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("标准版"));
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.id.as_str())
                .collect::<Vec<_>>(),
            vec!["workbuddy.credits", "workbuddy.rewards"]
        );
        assert_eq!(usage.windows[0].used_fraction, 1_799.5 / 6_000.0);
        assert_eq!(
            usage.windows[0].resets_at,
            Some(cst(2026, 12, 24, 12, 44, 13))
        );
        let expiry = usage.windows[1].next_expiry.as_ref().expect("expiry");
        assert_eq!(expiry.at, cst(2026, 12, 9, 17, 11, 10));
        assert_eq!(expiry.amount, 600.5);
        assert_eq!(expiry.lots, Some(2));
        assert_eq!(expiry.total_amount, Some(700.5));
    }

    #[tokio::test]
    async fn desktop_uses_private_channel_and_never_sends_browser_cookie() {
        use pulse_platform::{Response, replay::ReplayHttp};
        let mut env = pulse_platform::replay::offline("/home/user".into(), now());
        let mock = |path: &str, data: Value| {
            let mut request = Request::get(format!("pulse-workbuddy://desktop{path}"));
            request.method = "POST".into();
            request.body = Some(b"{}".to_vec());
            (
                request,
                Ok(Response {
                    status: 200,
                    headers: Default::default(),
                    body: json!({"code":0,"data":data}).to_string().into_bytes(),
                }),
            )
        };
        let http = std::sync::Arc::new(ReplayHttp::new(vec![
            mock(SUMMARY_PATH, json!({"Packages":[]})),
            mock(ENTERPRISE_PATH, json!({"limitNum":100,"credit":35})),
        ]));
        env.http = http.clone();
        let mut settings = Map::new();
        settings.insert("connected".into(), json!(true));
        let usage = WorkBuddy
            .fetch(FetchContext {
                account: account(),
                credential: Some("sid=test".into()),
                server_address: None,
                site: None,
                source: UsageSource::DesktopApp,
                settings: &settings,
                env: &env,
            })
            .await;
        assert!(http.finish().is_ok());
        assert_eq!(usage.origin, Some(UsageRoute::DesktopSession));
        assert_eq!(usage.windows[0].used_fraction, 0.35);
    }

    // WorkBuddyTests.closed, WorkBuddyTests.pinnedToApp (replay desktop is closed)
    #[test]
    fn desktop_not_running_source() {
        let env = pulse_platform::replay::offline("/home/user".into(), now());
        let settings = Map::new();
        let ctx = FetchContext {
            account: account(),
            credential: Some("sid=abc".into()),
            server_address: None,
            site: None,
            source: UsageSource::DesktopApp,
            settings: &settings,
            env: &env,
        };
        let provider = WorkBuddy;
        let usage = futures_ready(provider.fetch(ctx));
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::LocalAppNotRunning
            }
        );
        assert_eq!(usage.attempts.len(), 1);
        assert_eq!(usage.attempts[0].route, UsageRoute::DesktopSession);
    }
    fn futures_ready<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll, Waker};
        let mut future = std::pin::pin!(future);
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("future did not complete"),
        }
    }
}

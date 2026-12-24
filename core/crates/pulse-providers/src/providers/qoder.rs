use crate::{Billing, Credential, FetchContext, ProviderMeta, Site, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use pulse_model::{
    Amounts, Expiry, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageRoute,
    UsageScope, UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub struct Qoder;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Qoder,
    display_name: "Qoder",
    billing: Billing::Subscription,
    icon_resource: "qoder",
    credential: Credential::SessionCookie {
        host: "qoder.com",
        cookies: &["(whole session)"],
    },
    brand_colour: Some(0x2ADB5C),
    routes: &[UsageSource::Automatic],
    sites: &[
        Site {
            id: "international",
            name: "qoder.com",
            host: "qoder.com",
            sign_in: "qoder.com",
            cookies: &["(whole session)"],
        },
        Site {
            id: "china",
            name: "qoder.com.cn",
            host: "qoder.com.cn",
            sign_in: "qoder.com.cn",
            cookies: &["(whole session)"],
        },
    ],
    setup_slug: "qoder",
    discovery_paths: &[
        "Library/Application Support/Qoder",
        "Library/Application Support/QoderCN",
        "/Applications/Qoder.app",
        "Applications/Qoder.app",
    ],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SiteChoice {
    International,
    China,
}
impl SiteChoice {
    fn from_context(site: Option<&Site>) -> Self {
        match site.map(|site| site.id) {
            Some("china") => Self::China,
            _ => Self::International,
        }
    }
    fn host(self) -> &'static str {
        match self {
            Self::International => "qoder.com",
            Self::China => "qoder.com.cn",
        }
    }
    fn origin(self) -> String {
        format!("https://{}", self.host())
    }
    fn usage_url(self) -> String {
        format!("{}/api/v2/me/usages/big_model_credits", self.origin())
    }
    fn histories_url(self, page: i64, from: Instant, to: Instant) -> String {
        format!(
            "{}/api/v1/me/usages/big_model_credits/histories?page={page}&page_size=500&start_time={}&end_time={}&order_by=begin_at&order=-1",
            self.origin(),
            from.timestamp_millis(),
            to.timestamp_millis()
        )
    }
    fn account_page(self) -> String {
        format!("{}/account/usage", self.origin())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum QoderError {
    MissingCookie,
    InvalidCookie,
    SessionExpired,
    UnreadableReply,
    RateLimited,
    ServerError,
    Unreachable,
}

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

fn trim_spaces(text: &str) -> &str {
    text.trim_matches(' ')
}

pub(crate) fn normalize_cookie(input: &str) -> Result<String, QoderError> {
    if input.chars().any(|c| {
        let value = c as u32;
        !(32..=126).contains(&value)
    }) {
        return Err(QoderError::InvalidCookie);
    }
    let trimmed = trim_spaces(input);
    let header = if trimmed
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("cookie:"))
    {
        trim_spaces(trimmed.get(7..).unwrap_or(""))
    } else {
        trimmed
    };
    if header.is_empty() {
        return Err(QoderError::MissingCookie);
    }
    if header.len() > 32_768 {
        return Err(QoderError::InvalidCookie);
    }
    let mut kept: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for pair in header.split(';').filter(|pair| !pair.is_empty()) {
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        let name = trim_spaces(name);
        let value = trim_spaces(value);
        if name.is_empty() || value.is_empty() {
            continue;
        }
        let lowered = name.to_ascii_lowercase();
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
        return Err(QoderError::InvalidCookie);
    }
    Ok(kept.join("; "))
}

#[derive(Clone, Copy)]
struct Pool {
    used: f64,
    limit: f64,
    remaining: Option<f64>,
}
#[derive(Clone, Copy)]
struct Pack {
    remaining: f64,
    expires_at: Instant,
}
#[derive(Clone)]
struct Part {
    pool: Pool,
    packs: Vec<Pack>,
}
struct Snapshot {
    personal: Pool,
    shared: Option<Pool>,
    resets_at: Option<Instant>,
    packs: Vec<Pack>,
    plan: Option<Part>,
    resource_pack: Option<Part>,
    dedicated: Option<Part>,
}

fn double_value(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        _ => None,
    }
}

fn bool_value(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        _ => None,
    }
}

fn either_value<'a>(object: &'a Map<String, Value>, camel: &str, snake: &str) -> Option<&'a Value> {
    if let Some(value) = object.get(camel) {
        if !value.is_null() {
            return Some(value);
        }
    }
    if let Some(value) = object.get(snake) {
        if !value.is_null() {
            return Some(value);
        }
    }
    None
}

fn strict_double(object: &Map<String, Value>, camel: &str, snake: &str) -> Result<Option<f64>, ()> {
    match either_value(object, camel, snake) {
        Some(value) => double_value(value).map(Some).ok_or(()),
        None => Ok(None),
    }
}

fn from_epoch(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let millis = (seconds * 1000.0).round();
    if !millis.is_finite() || millis < i64::MIN as f64 || millis > i64::MAX as f64 {
        return None;
    }
    DateTime::from_timestamp_millis(millis as i64)
}

fn date_field(object: &Map<String, Value>, name: &str) -> Option<Instant> {
    let value = object.get(name)?;
    if let Value::String(text) = value {
        return DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|date| date.with_timezone(&Utc));
    }
    let stamp = double_value(value)?;
    if !stamp.is_finite() || stamp <= 0.0 {
        return None;
    }
    let seconds = if stamp > 10_000_000_000.0 {
        stamp / 1000.0
    } else {
        stamp
    };
    from_epoch(seconds)
}

struct Summary {
    used: Option<f64>,
    limit: Option<f64>,
    remaining: Option<f64>,
}
fn decode_summary(value: &Value) -> Result<Summary, ()> {
    let object = value.as_object().ok_or(())?;
    Ok(Summary {
        used: strict_double(object, "usedValue", "used_value")?,
        limit: strict_double(object, "limitValue", "limit_value")?,
        remaining: strict_double(object, "remainingValue", "remaining_value")?,
    })
}

struct Detail {
    remaining: Option<f64>,
    expires_at: Option<Instant>,
    is_active: Option<bool>,
}
fn decode_detail(value: &Value) -> Result<Detail, ()> {
    let object = value.as_object().ok_or(())?;
    Ok(Detail {
        remaining: either_value(object, "remainingValue", "remaining_value").and_then(double_value),
        expires_at: date_field(object, "expiresAt").or_else(|| date_field(object, "expires_at")),
        is_active: either_value(object, "isActive", "is_active").and_then(bool_value),
    })
}

struct Container {
    summary: Option<Summary>,
    details: Option<Vec<Detail>>,
}
fn decode_container(value: &Value) -> Result<Container, ()> {
    let object = value.as_object().ok_or(())?;
    let summary = match either_value(object, "quotaSummary", "quota_summary") {
        Some(value) => Some(decode_summary(value)?),
        None => None,
    };
    let details = either_value(object, "quotaDetail", "quota_detail").and_then(|value| {
        let items = value.as_array()?;
        items
            .iter()
            .map(decode_detail)
            .collect::<Result<Vec<_>, _>>()
            .ok()
    });
    Ok(Container { summary, details })
}

struct Reply {
    total_quota: Option<Container>,
    shared_quota: Option<Container>,
    next_reset: Option<Instant>,
    plan_quota: Option<Container>,
    resource_package_quota: Option<Container>,
    dedicated_resource_package_quota: Option<Container>,
}
fn decode_reply(value: &Value) -> Result<Reply, ()> {
    let object = value.as_object().ok_or(())?;
    let total_quota = match either_value(object, "totalQuota", "total_quota") {
        Some(value) => Some(decode_container(value)?),
        None => None,
    };
    let shared_quota = match either_value(object, "sharedQuota", "shared_quota") {
        Some(value) => Some(decode_container(value)?),
        None => None,
    };
    let next_reset =
        date_field(object, "nextResetAt").or_else(|| date_field(object, "next_reset_at"));
    let plan_quota = either_value(object, "planQuota", "plan_quota")
        .and_then(|value| decode_container(value).ok());
    let resource_package_quota =
        either_value(object, "resourcePackageQuota", "resource_package_quota")
            .and_then(|value| decode_container(value).ok());
    let dedicated_resource_package_quota = either_value(
        object,
        "dedicatedResourcePackageQuota",
        "dedicated_resource_package_quota",
    )
    .and_then(|value| decode_container(value).ok());
    Ok(Reply {
        total_quota,
        shared_quota,
        next_reset,
        plan_quota,
        resource_package_quota,
        dedicated_resource_package_quota,
    })
}

fn pool(summary: &Summary) -> Option<Pool> {
    let used = summary.used?;
    let limit = summary.limit?;
    if !used.is_finite() || !limit.is_finite() || used < 0.0 || limit < 0.0 {
        return None;
    }
    let remaining = summary
        .remaining
        .filter(|value| value.is_finite() && *value >= 0.0);
    Some(Pool {
        used,
        limit,
        remaining,
    })
}

fn packs(container: Option<&Container>) -> Vec<Pack> {
    let Some(container) = container else {
        return Vec::new();
    };
    container
        .details
        .iter()
        .flatten()
        .filter_map(|detail| {
            if detail.is_active == Some(false) {
                return None;
            }
            let remaining = detail.remaining?;
            if !remaining.is_finite() || remaining <= 0.0 {
                return None;
            }
            let expires_at = detail.expires_at?;
            Some(Pack {
                remaining,
                expires_at,
            })
        })
        .collect()
}

fn part(container: Option<&Container>) -> Option<Part> {
    let container = container?;
    let pool = pool(container.summary.as_ref()?)?;
    Some(Part {
        pool,
        packs: packs(Some(container)),
    })
}

fn parse_snapshot(data: &[u8]) -> Result<Snapshot, QoderError> {
    let value: Value = serde_json::from_slice(data).map_err(|_| QoderError::UnreadableReply)?;
    let reply = decode_reply(&value).map_err(|_| QoderError::UnreadableReply)?;
    let personal = reply
        .total_quota
        .as_ref()
        .and_then(|container| container.summary.as_ref())
        .and_then(pool)
        .ok_or(QoderError::UnreadableReply)?;
    let shared = match reply.shared_quota.as_ref() {
        Some(container) => {
            let pool = container
                .summary
                .as_ref()
                .and_then(pool)
                .ok_or(QoderError::UnreadableReply)?;
            (pool.limit > 0.0).then_some(pool)
        }
        None => None,
    };
    Ok(Snapshot {
        personal,
        shared,
        resets_at: reply.next_reset,
        packs: packs(reply.total_quota.as_ref()),
        plan: part(reply.plan_quota.as_ref()),
        resource_pack: part(reply.resource_package_quota.as_ref()),
        dedicated: part(reply.dedicated_resource_package_quota.as_ref()),
    })
}

fn window(pool: Pool, id: &str, kind: Kind, resets_at: Option<Instant>) -> Option<UsageWindow> {
    if !pool.limit.is_finite() || pool.limit <= 0.0 {
        return None;
    }
    let fraction = (pool.used / pool.limit).clamp(0.0, 1.0);
    let mut window = UsageWindow::new(id, kind, fraction, 30 * 86_400, resets_at);
    window.reports_length = false;
    window.is_exhausted = match pool.remaining {
        Some(remaining) => remaining <= 0.0,
        None => pool.used >= pool.limit,
    };
    window.amounts = Some(Amounts {
        used: pool.used,
        remaining: pool.remaining,
        limit: pool.limit,
        currency: None,
    });
    Some(window)
}

fn next_expiry(
    packs: &[Pack],
    now: Instant,
    remaining: Option<f64>,
    day: impl Fn(Instant) -> NaiveDate,
) -> Option<Expiry> {
    let parts: Vec<(f64, Instant)> = packs
        .iter()
        .map(|pack| (pack.remaining, pack.expires_at))
        .collect();
    let mut expiry = Expiry::soonest(&parts, now, day)?;
    if let Some(remaining) = remaining {
        expiry.covers_remainder = Some(expiry.total_amount.unwrap_or(expiry.amount) >= remaining);
    }
    Some(expiry)
}

fn windows_from(
    snapshot: &Snapshot,
    now: Instant,
    shows_parts: bool,
    day: impl Fn(Instant) -> NaiveDate + Copy,
) -> Vec<UsageWindow> {
    let mut windows: Vec<UsageWindow> = Vec::new();
    let resets_at = snapshot.resets_at.filter(|at| *at > now);
    if let Some(mut window) = window(snapshot.personal, "qoder.credits", Kind::Credits, resets_at) {
        window.next_expiry = next_expiry(&snapshot.packs, now, snapshot.personal.remaining, day);
        windows.push(window);
    }
    if shows_parts && !windows.is_empty() {
        let parts: [(Option<&Part>, &str, Kind, Option<Instant>); 3] = [
            (
                snapshot.plan.as_ref(),
                "qoder.plan",
                Kind::PlanCredits,
                resets_at,
            ),
            (
                snapshot.resource_pack.as_ref(),
                "qoder.pack",
                Kind::TopUp,
                None,
            ),
            (
                snapshot.dedicated.as_ref(),
                "qoder.dedicated",
                Kind::DedicatedCredits,
                None,
            ),
        ];
        let mut drawn: Vec<UsageWindow> = Vec::new();
        for (part, id, kind, reset) in parts {
            let Some(part) = part else {
                continue;
            };
            let Some(mut window) = window(part.pool, id, kind, reset) else {
                continue;
            };
            window.next_expiry = next_expiry(&part.packs, now, part.pool.remaining, day);
            drawn.push(window);
        }
        if drawn.len() > 1 {
            if let Some(total) = windows.first_mut() {
                total.next_expiry = None;
            }
            windows.extend(drawn);
        }
    }
    if let Some(shared) = snapshot.shared {
        if let Some(window) = window(shared, "qoder.shared", Kind::SharedCredits, None) {
            windows.push(window);
        }
    }
    windows
}

fn request(url: &str, cookie: &str, site: SiteChoice) -> Request {
    let mut request = Request::get(url);
    request.headers.insert("Cookie".into(), cookie.to_owned());
    request
        .headers
        .insert("Accept".into(), "application/json, text/plain, */*".into());
    request.headers.insert("Origin".into(), site.origin());
    request
        .headers
        .insert("Referer".into(), site.account_page());
    request
        .headers
        .insert("X-Requested-With".into(), "XMLHttpRequest".into());
    request.headers.insert("Bx-V".into(), "2.5.35".into());
    request.headers.insert(
        "User-Agent".into(),
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
         (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36"
            .into(),
    );
    request
}

async fn fetch_snapshot(
    ctx: &FetchContext<'_>,
    raw_cookie: &str,
    site: SiteChoice,
) -> Result<Snapshot, QoderError> {
    let cookie = normalize_cookie(raw_cookie)?;
    let request = request(&site.usage_url(), &cookie, site);
    let reply = ctx
        .env
        .http
        .send(request)
        .await
        .map_err(|_| QoderError::Unreachable)?;
    match reply.status {
        200 => parse_snapshot(&reply.body),
        300..=399 | 401 | 403 => Err(QoderError::SessionExpired),
        429 => Err(QoderError::RateLimited),
        500..=599 => Err(QoderError::ServerError),
        _ => Err(QoderError::UnreadableReply),
    }
}

pub struct QoderCreditDay {
    pub date: Instant,
    pub used: f64,
    pub charged: f64,
}

pub struct QoderCreditDays {
    pub days: Vec<QoderCreditDay>,
}

impl QoderCreditDays {
    pub const SPAN: usize = 31;

    pub fn total(&self, count: usize) -> (f64, f64) {
        self.days
            .iter()
            .skip(self.days.len().saturating_sub(count))
            .fold((0., 0.), |(used, charged), d| {
                (used + d.used, charged + d.charged)
            })
    }
}

// Outer None means the page did not establish a usable continuation.
fn following(info: &Map<String, Value>, page: i64) -> Option<Option<i64>> {
    let integer = |camel, snake| {
        let value = either_value(info, camel, snake)?;
        value.as_i64().or_else(|| {
            let n = value.as_f64()?;
            (n.fract() == 0. && n >= i64::MIN as f64 && n < -(i64::MIN as f64)).then_some(n as i64)
        })
    };
    let last = integer("lastPage", "last_page");
    match integer("nextPage", "next_page") {
        Some(next) if next > 0 && last.is_none_or(|end| page < end) => {
            (next > page && last.is_none_or(|end| next <= end)).then_some(Some(next))
        }
        _ => Some(None),
    }
}

/// Called separately when opening Qoder's credit history. Never part of a
/// regular refresh. An incomplete month must not be reported as a quiet one.
pub async fn fetch_credit_days(
    env: &pulse_platform::Env,
    raw_cookie: &str,
    site: Option<&Site>,
) -> Option<QoderCreditDays> {
    let cookie = normalize_cookie(raw_cookie).ok()?;
    let site = SiteChoice::from_context(site);
    let clock = env.clock.as_ref();
    let now = clock.now();
    let today = clock.local_day(now);
    let first = today.checked_sub_days(chrono::Days::new((QoderCreditDays::SPAN - 1) as u64))?;
    let mut result = QoderCreditDays {
        days: Vec::with_capacity(QoderCreditDays::SPAN),
    };
    for day in first.iter_days().take(QoderCreditDays::SPAN) {
        result.days.push(QoderCreditDay {
            date: clock.start_of_day(day)?,
            used: 0.,
            charged: 0.,
        });
    }
    let from = result.days.first()?.date;
    let mut page = 1;
    for _ in 0..6 {
        let url = site.histories_url(page, from, now);
        let reply = env.http.send(request(&url, &cookie, site)).await.ok()?;
        if reply.status != 200 {
            return None;
        }
        let body: Value = serde_json::from_slice(&reply.body).ok()?;
        let info = either_value(body.as_object()?, "pageResult", "page_result")?.as_object()?;
        for record in body.get("data")?.as_array()? {
            let fields = record.as_object()?;
            let begin = date_field(fields, "beginAt").or_else(|| date_field(fields, "begin_at"))?;
            let used = double_value(either_value(fields, "originalCredits", "original_credits")?)?;
            let charged = double_value(fields.get("credits")?)?;
            if used < 0. || charged < 0. || !used.is_finite() || !charged.is_finite() {
                return None;
            }
            if begin >= from {
                let offset = (clock.local_day(begin) - first).num_days();
                if let Some(day) = result.days.get_mut(usize::try_from(offset).ok()?) {
                    day.used += used;
                    day.charged += charged;
                }
            }
        }
        match following(info, page)? {
            Some(next) => page = next,
            None => {
                let (used, charged) = result.total(QoderCreditDays::SPAN);
                let fits = |value: f64| value.round() < -(i64::MIN as f64);
                return (fits(used * 100.) && fits(charged)).then_some(result);
            }
        }
    }
    None
}

fn scope(site: SiteChoice, cookie: Option<&str>) -> Option<UsageScope> {
    let cookie = cookie.filter(|cookie| !cookie.is_empty())?;
    let identity = format!("{:x}", Sha256::digest(cookie.as_bytes()));
    Some(UsageScope {
        route: UsageRoute::WebSession,
        organization: Some(site.host().to_owned()),
        identity: Some(identity),
    })
}

#[async_trait]
impl UsageProvider for Qoder {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let site = SiteChoice::from_context(ctx.site);
        let now = ctx.env.clock.now();
        let shows_parts = ctx
            .settings
            .get("showsParts")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut usage = match ctx.credential.as_deref() {
            Some(cookie) if !cookie.is_empty() => match fetch_snapshot(&ctx, cookie, site).await {
                Ok(snapshot) => {
                    let windows = windows_from(&snapshot, now, shows_parts, |at| {
                        ctx.env.clock.local_day(at)
                    });
                    if windows.is_empty() {
                        ProviderUsage::unavailable(
                            ctx.account.clone(),
                            Unavailability::QoderNoCredits,
                        )
                    } else {
                        let mut usage =
                            ProviderUsage::new(ctx.account.clone(), State::Live, Some(now));
                        usage.windows = windows;
                        usage
                    }
                }
                Err(error) => {
                    let reason = match error {
                        QoderError::MissingCookie | QoderError::InvalidCookie => {
                            Unavailability::QoderSessionMissing
                        }
                        QoderError::SessionExpired => Unavailability::QoderSessionExpired,
                        QoderError::UnreadableReply => Unavailability::UnreadableReply,
                        QoderError::RateLimited => Unavailability::RateLimited,
                        QoderError::ServerError => Unavailability::ServerError,
                        QoderError::Unreachable => Unavailability::Unreachable,
                    };
                    ProviderUsage::unavailable(ctx.account.clone(), reason)
                }
            },
            _ => {
                ProviderUsage::unavailable(ctx.account.clone(), Unavailability::QoderSessionMissing)
            }
        };
        usage.source_scope = scope(site, ctx.credential.as_deref());
        usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn date(seconds: i64) -> Instant {
        DateTime::from_timestamp(seconds, 0).unwrap()
    }

    // QoderCreditDaysTests.paging
    #[test]
    fn history_paging() {
        for (page, next, last, expected) in [
            (1, None, 1, Some(None)),
            (1, Some(2), 3, Some(Some(2))),
            (3, Some(4), 3, Some(None)),
            (2, Some(1), 3, None),
            (2, Some(5), 3, None),
        ] {
            let info = serde_json::json!({"next_page": next, "last_page": last});
            assert_eq!(following(info.as_object().unwrap(), page), expected);
        }
    }

    // QoderParsingTests.normalizeDropsAnalytics
    #[test]
    fn normalize_drops_analytics() {
        assert_eq!(
            normalize_cookie(
                "_ga=GA1.1.9; _gcl_au=1.1; qoder_session=abc; Hm_lvt_x=1; cna=dev1; locale=zh"
            )
            .unwrap(),
            "qoder_session=abc; cna=dev1; locale=zh"
        );
    }

    // QoderParsingTests.normalizeAcceptsAPastedHeader
    #[test]
    fn normalize_accepts_a_pasted_header() {
        assert_eq!(
            normalize_cookie("Cookie: sid=abc; lang=en").unwrap(),
            "sid=abc; lang=en"
        );
    }

    // QoderParsingTests.normalizeRefusesControlCharacters
    #[test]
    fn normalize_refuses_control_characters() {
        assert_eq!(
            normalize_cookie("sid=abc\r\nX-Injected: 1"),
            Err(QoderError::InvalidCookie)
        );
    }

    // QoderParsingTests.normalizeNeedsSomethingOfTheHost
    #[test]
    fn normalize_needs_something_of_the_host() {
        assert_eq!(
            normalize_cookie("_ga=1; _gid=2"),
            Err(QoderError::InvalidCookie)
        );
        assert_eq!(normalize_cookie("Cookie: "), Err(QoderError::MissingCookie));
    }

    // QoderParsingTests.normalizeKeepsFirstOfRepeatedName
    #[test]
    fn normalize_keeps_first_of_repeated_name() {
        assert_eq!(
            normalize_cookie("sid=first; sid=second").unwrap(),
            "sid=first"
        );
    }

    // QoderParsingTests.parsesCamelCase
    #[test]
    fn parses_camel_case() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits.json"
        ))
        .unwrap();
        assert_eq!(snapshot.personal.used, 125.0);
        assert_eq!(snapshot.personal.limit, 500.0);
        assert_eq!(snapshot.personal.remaining, Some(375.0));
        assert!(snapshot.shared.is_none());
        let reset = date(1_725_148_800);
        assert_eq!(snapshot.resets_at, Some(reset));
        let before = reset - chrono::TimeDelta::seconds(86_400);
        let windows = windows_from(&snapshot, before, false, |at| at.date_naive());
        assert_eq!(windows.len(), 1);
        let window = &windows[0];
        assert_eq!(window.kind, Kind::Credits);
        assert_eq!(window.used_fraction, 0.25);
        assert_eq!(window.resets_at, Some(reset));
        assert!(!window.reports_length);
        assert!(!window.is_exhausted);
        let amounts = window.amounts.as_ref().unwrap();
        assert_eq!(amounts.used, 125.0);
        assert_eq!(amounts.remaining, Some(375.0));
        assert_eq!(amounts.limit, 500.0);
    }

    // QoderParsingTests.parsesSnakeCase
    #[test]
    fn parses_snake_case() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits-snake.json"
        ))
        .unwrap();
        assert_eq!(snapshot.personal.used, 125.0);
        assert_eq!(snapshot.personal.limit, 500.0);
        assert_eq!(snapshot.personal.remaining, Some(375.0));
        assert_eq!(snapshot.resets_at, Some(date(1_725_148_800)));
    }

    // QoderParsingTests.teamPoolIsItsOwnRing
    #[test]
    fn team_pool_is_its_own_ring() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits-team.json"
        ))
        .unwrap();
        let windows = windows_from(&snapshot, date(1_725_148_800 - 86_400), false, |at| {
            at.date_naive()
        });
        assert_eq!(
            windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Credits, Kind::SharedCredits]
        );
        assert_eq!(windows[0].used_fraction, 1.0);
        assert!(windows[0].is_exhausted);
        assert_eq!(windows[1].used_fraction, 0.2);
        assert!(!windows[1].is_exhausted);
        assert_eq!(windows[1].resets_at, None);
    }

    // QoderParsingTests.staleResetIsDropped
    #[test]
    fn stale_reset_is_dropped() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits-trial-stale-reset.json"
        ))
        .unwrap();
        assert_eq!(snapshot.personal.used, 14.0);
        assert_eq!(snapshot.personal.limit, 600.0);
        assert_eq!(snapshot.personal.remaining, Some(586.0));
        let expected_reset = DateTime::from_timestamp(1_787_304_668, 180_000_000).unwrap();
        assert_eq!(snapshot.resets_at, Some(expected_reset));
        let read = date(1_790_179_680);
        let windows = windows_from(&snapshot, read, false, |at| at.date_naive());
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].resets_at, None);
        assert!(!windows[0].is_exhausted);
        let expiry = windows[0].next_expiry.as_ref().unwrap();
        assert_eq!(expiry.amount, 86.0);
        assert_eq!(
            expiry.at,
            DateTime::from_timestamp(1_792_313_971, 562_000_000).unwrap()
        );
        assert_eq!(expiry.lots, Some(6));
        assert_eq!(expiry.total_amount, Some(586.0));
        assert_eq!(expiry.covers_remainder, Some(true));
    }

    // QoderParsingTests.packsAreRead
    #[test]
    fn packs_are_read() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits-trial-stale-reset.json"
        ))
        .unwrap();
        assert_eq!(snapshot.packs.len(), 6);
        let sum: f64 = snapshot.packs.iter().map(|pack| pack.remaining).sum();
        assert_eq!(sum, 586.0);
    }

    // QoderParsingTests.sameDayPacksAddUp
    #[test]
    fn same_day_packs_add_up() {
        let now = date(1_790_000_000);
        let morning = now + chrono::TimeDelta::seconds(3 * 86_400);
        let packs = vec![
            Pack {
                remaining: 40.0,
                expires_at: now - chrono::TimeDelta::seconds(60),
            },
            Pack {
                remaining: 100.0,
                expires_at: morning + chrono::TimeDelta::seconds(3_600),
            },
            Pack {
                remaining: 86.0,
                expires_at: morning,
            },
            Pack {
                remaining: 100.0,
                expires_at: morning + chrono::TimeDelta::seconds(2 * 86_400),
            },
        ];
        let expiry = next_expiry(&packs, now, Some(1_000.0), |at| at.date_naive()).unwrap();
        assert_eq!(expiry.amount, 186.0);
        assert_eq!(expiry.at, morning);
        assert_eq!(expiry.lots, Some(2));
        assert_eq!(expiry.total_amount, Some(286.0));
        assert_eq!(expiry.covers_remainder, Some(false));
        assert!(next_expiry(&[], now, None, |at| at.date_naive()).is_none());
    }

    // QoderParsingTests.unreadableDetailIsNoExpiry
    #[test]
    fn unreadable_detail_is_no_expiry() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits.json"
        ))
        .unwrap();
        assert!(snapshot.packs.is_empty());
        let odd = parse_snapshot(
            br#"{"total_quota":{"quota_summary":{"used_value":1,"limit_value":10},"quota_detail":"soon"}}"#,
        )
        .unwrap();
        assert_eq!(odd.personal.limit, 10.0);
        assert!(odd.packs.is_empty());
    }

    // QoderParsingTests.zeroLimitDrawsNothing
    #[test]
    fn zero_limit_draws_nothing() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits-none.json"
        ))
        .unwrap();
        assert!(snapshot.shared.is_none());
        assert!(
            windows_from(&snapshot, date(1_725_148_800 - 86_400), false, |at| {
                at.date_naive()
            })
            .is_empty()
        );
    }

    // QoderParsingTests.missingSummaryIsUnreadable
    #[test]
    fn missing_summary_is_unreadable() {
        for body in [
            r#"{"quotaKey":"big_model_credits"}"#,
            "<html>sign in</html>",
            r#"{"totalQuota":{"quotaSummary":{"usedValue":-1,"limitValue":5}}}"#,
        ] {
            assert_eq!(
                parse_snapshot(body.as_bytes()).err(),
                Some(QoderError::UnreadableReply)
            );
        }
    }

    // QoderParsingTests.exhaustionFollowsTheRemainder
    #[test]
    fn exhaustion_follows_the_remainder() {
        let before = date(1_725_148_800 - 86_400);
        let stated = Snapshot {
            personal: Pool {
                used: 10.0,
                limit: 10.0,
                remaining: Some(3.0),
            },
            shared: None,
            resets_at: None,
            packs: vec![],
            plan: None,
            resource_pack: None,
            dedicated: None,
        };
        assert_eq!(
            windows_from(&stated, before, false, |at| at.date_naive())
                .first()
                .map(|w| w.is_exhausted),
            Some(false)
        );
        let silent = Snapshot {
            personal: Pool {
                used: 10.0,
                limit: 10.0,
                remaining: None,
            },
            ..stated
        };
        assert_eq!(
            windows_from(&silent, before, false, |at| at.date_naive())
                .first()
                .map(|w| w.is_exhausted),
            Some(true)
        );
    }

    // QoderParsingTests.purchaseIsNotAReset
    #[test]
    fn purchase_is_not_a_reset() {
        let reset = date(1_725_148_800);
        let read = reset - chrono::TimeDelta::seconds(86_400);
        let bought = Snapshot {
            personal: Pool {
                used: 450.0,
                limit: 2_500.0,
                remaining: Some(2_050.0),
            },
            shared: None,
            resets_at: Some(reset),
            packs: vec![],
            plan: None,
            resource_pack: None,
            dedicated: None,
        };
        let window = windows_from(&bought, read, false, |at| at.date_naive())
            .into_iter()
            .next()
            .unwrap();
        assert!(!window.has_turned_over(0.9, Some(reset)));

        let team = Snapshot {
            personal: Pool {
                used: 0.0,
                limit: 10.0,
                remaining: Some(10.0),
            },
            shared: Some(Pool {
                used: 10.0,
                limit: 5_000.0,
                remaining: Some(4_990.0),
            }),
            resets_at: None,
            packs: vec![],
            plan: None,
            resource_pack: None,
            dedicated: None,
        };
        let shared = windows_from(&team, read, false, |at| at.date_naive())
            .into_iter()
            .last()
            .unwrap();
        assert!(!shared.has_turned_over(0.9, None));

        let renewed = Snapshot {
            personal: Pool {
                used: 5.0,
                limit: 500.0,
                remaining: Some(495.0),
            },
            shared: None,
            resets_at: Some(reset + chrono::TimeDelta::seconds(30 * 86_400)),
            packs: vec![],
            plan: None,
            resource_pack: None,
            dedicated: None,
        };
        let next = windows_from(&renewed, read, false, |at| at.date_naive())
            .into_iter()
            .next()
            .unwrap();
        assert!(next.has_turned_over(0.9, Some(reset)));
    }

    const PARTS_READ: i64 = 1_791_590_400;

    // QoderParsingTests.partsAreRead
    #[test]
    fn parts_are_read() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits-parts.json"
        ))
        .unwrap();
        assert_eq!(snapshot.personal.used, 6_068.0);
        assert_eq!(snapshot.personal.limit, 14_000.0);
        assert_eq!(snapshot.personal.remaining, Some(7_932.0));
        let plan = snapshot.plan.as_ref().unwrap();
        assert_eq!(plan.pool.used, 157.0);
        assert_eq!(plan.pool.limit, 6_000.0);
        assert_eq!(plan.pool.remaining, Some(5_843.0));
        let pack = snapshot.resource_pack.as_ref().unwrap();
        assert_eq!(pack.pool.used, 1_900.0);
        assert_eq!(pack.pool.limit, 2_000.0);
        assert_eq!(pack.pool.remaining, Some(100.0));
        let dedicated = snapshot.dedicated.as_ref().unwrap();
        assert_eq!(dedicated.pool.used, 4_011.0);
        assert_eq!(dedicated.pool.limit, 6_000.0);
        assert_eq!(dedicated.pool.remaining, Some(1_989.0));
    }

    // QoderParsingTests.partsFollowTheTotal
    #[test]
    fn parts_follow_the_total() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits-parts.json"
        ))
        .unwrap();
        let read = date(PARTS_READ);
        let plain = windows_from(&snapshot, read, false, |at| at.date_naive());
        assert_eq!(
            plain.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["qoder.credits"]
        );
        let windows = windows_from(&snapshot, read, true, |at| at.date_naive());
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec![
                "qoder.credits",
                "qoder.plan",
                "qoder.pack",
                "qoder.dedicated"
            ]
        );
        assert_eq!(
            windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![
                Kind::Credits,
                Kind::PlanCredits,
                Kind::TopUp,
                Kind::DedicatedCredits
            ]
        );
        assert_eq!(windows[2].used_fraction, 0.95);
        let mut usage = ProviderUsage::new(
            pulse_model::AccountKey::primary(ProviderId::Qoder),
            State::Live,
            Some(read),
        );
        usage.windows = windows;
        assert_eq!(
            usage.headline_window(None).map(|w| w.id.as_str()),
            Some("qoder.pack")
        );
    }

    // QoderParsingTests.partsKeepTheirOwnDates
    #[test]
    fn parts_keep_their_own_dates() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits-parts.json"
        ))
        .unwrap();
        let read = date(PARTS_READ);
        let windows = windows_from(&snapshot, read, true, |at| at.date_naive());
        let reset = DateTime::from_timestamp(1_794_186_000, 0).unwrap();
        let lapse = DateTime::from_timestamp(1_794_063_600, 0).unwrap();
        assert_eq!(
            windows.iter().map(|w| w.resets_at).collect::<Vec<_>>(),
            vec![Some(reset), Some(reset), None, None]
        );
        assert!(windows[0].next_expiry.is_none());
        assert!(windows[1].next_expiry.is_none());
        assert!(windows[2].next_expiry.is_none());
        let expiry = windows[3].next_expiry.as_ref().unwrap();
        assert_eq!(expiry.amount, 1_989.0);
        assert_eq!(expiry.at, lapse);
        assert_eq!(expiry.covers_remainder, Some(true));
        assert_eq!(expiry.lots, None);
        assert!(!windows[1].has_turned_over(0.9, Some(reset)));
        assert!(!windows[3].has_turned_over(0.9, None));
    }

    // QoderParsingTests.totalKeepsExpiryAlone
    #[test]
    fn total_keeps_expiry_alone() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits-parts.json"
        ))
        .unwrap();
        let windows = windows_from(&snapshot, date(PARTS_READ), false, |at| at.date_naive());
        let expiry = windows[0].next_expiry.as_ref().unwrap();
        assert_eq!(expiry.amount, 1_989.0);
        assert_eq!(expiry.covers_remainder, Some(false));
    }

    // QoderParsingTests.onePartIsTheTotal
    #[test]
    fn one_part_is_the_total() {
        let snapshot = parse_snapshot(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/qoder-credits-trial-stale-reset.json"
        ))
        .unwrap();
        let windows = windows_from(&snapshot, date(1_790_179_680), true, |at| at.date_naive());
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["qoder.credits"]
        );
    }

    // QoderParsingTests.unreadablePartIsDropped
    #[test]
    fn unreadable_part_is_dropped() {
        let reply = br#"
        { "total_quota": { "quota_summary": { "used_value": 10, "limit_value": 100, "remaining_value": 90 } },
          "plan_quota": { "quota_summary": { "used_value": "many", "limit_value": 50 } },
          "resource_package_quota": "nonsense"
        }
        "#;
        let snapshot = parse_snapshot(reply).unwrap();
        assert_eq!(snapshot.personal.used, 10.0);
        assert_eq!(snapshot.personal.limit, 100.0);
        assert_eq!(snapshot.personal.remaining, Some(90.0));
        assert!(snapshot.plan.is_none());
        assert!(snapshot.resource_pack.is_none());
    }

    // QoderParsingTests.sitesStayApart
    #[test]
    fn sites_stay_apart() {
        assert_eq!(
            SiteChoice::International.usage_url(),
            "https://qoder.com/api/v2/me/usages/big_model_credits"
        );
        assert_eq!(
            SiteChoice::China.usage_url(),
            "https://qoder.com.cn/api/v2/me/usages/big_model_credits"
        );
        assert_eq!(
            SiteChoice::China.account_page(),
            "https://qoder.com.cn/account/usage"
        );
    }

    #[test]
    fn date_parsing() {
        let object = serde_json::json!({"at": 1_794_186_000_000.0})
            .as_object()
            .cloned()
            .unwrap();
        assert_eq!(
            date_field(&object, "at"),
            Some(chrono::Utc.timestamp_opt(1_794_186_000, 0).unwrap())
        );
        let object = serde_json::json!({"at": "2024-09-01T00:00:00Z"})
            .as_object()
            .cloned()
            .unwrap();
        assert_eq!(date_field(&object, "at"), Some(date(1_725_148_800)));
        let zero = serde_json::json!({"at": 0}).as_object().cloned().unwrap();
        assert_eq!(date_field(&zero, "at"), None);
    }
}

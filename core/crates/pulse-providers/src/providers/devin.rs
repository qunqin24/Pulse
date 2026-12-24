use crate::{
    Billing, Credential as ProviderCredential, FetchContext, ProviderMeta, UsageProvider,
    browser_sessions::Live, profile_http,
};
use async_trait::async_trait;
use chrono::{NaiveDate, NaiveTime, Utc};
use pulse_model::{
    Attempt, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageRoute,
    UsageScope, UsageSource, UsageWindow,
};
use pulse_platform::{Clock, Files};
use rusqlite::Connection;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use url::Url;

pub struct Devin;
/// Where the browser keeps the session. The second is a fallback: the older
/// storefront leaves the same two values.
pub(crate) const ORIGINS: [&str; 2] = ["https://app.devin.ai", "https://windsurf.com"];
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Devin,
    display_name: "Devin",
    billing: Billing::Subscription,
    icon_resource: "devin",
    credential: ProviderCredential::BrowserStorage {
        origin: "https://app.devin.ai",
        keys: &[
            "auth1_session",
            "last-internal-org-for-external-org-v1-*",
            "devin_auth1_token",
            "devin_primary_org_id",
        ],
    },
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::Endpoint,
        UsageSource::Tooling,
    ],
    sites: &[],
    setup_slug: "devin",
    discovery_paths: &[
        "Library/Application Support/Devin/User/globalStorage/state.vscdb",
        "Library/Application Support/Windsurf/User/globalStorage/state.vscdb",
    ],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

/// A pasted bearer token and, beside it, the organization its quota path is
/// scoped by. The app-cache route needs no credential.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Credential {
    token: String,
    organization: Option<String>,
}

fn is_internal_id(value: &str) -> bool {
    value.starts_with("org_") || value.starts_with("org-")
}

/// Reduces a slug, `org_…` id or `app.devin.ai` URL to the API's path segment.
fn normalize(raw: &str) -> Option<String> {
    let mut value = raw.trim_matches(char::is_whitespace).to_owned();
    if value.is_empty() {
        return None;
    }

    if let Ok(url) = Url::parse(&value) {
        if let Some(host) = url.host_str() {
            let host = host.to_ascii_lowercase();
            if host == "devin.ai" || host.ends_with(".devin.ai") {
                let segments: Vec<&str> = url
                    .path()
                    .split('/')
                    .filter(|segment| !segment.is_empty())
                    .collect();
                if let (Some(first), Some(second)) = (segments.first(), segments.get(1)) {
                    if *first == "org" || *first == "organizations" {
                        value = format!("{first}/{second}");
                    }
                }
            }
        }
    }

    value = value.trim_matches('/').to_owned();
    if value.is_empty() {
        return None;
    }
    if value.starts_with("org/") || value.starts_with("organizations/") {
        return Some(value);
    }
    Some(if is_internal_id(&value) {
        format!("organizations/{value}")
    } else {
        format!("org/{value}")
    })
}

impl Credential {
    fn pasted(pasted: Option<&str>) -> Option<Self> {
        let mut text = pasted
            .unwrap_or("")
            .trim_matches(char::is_whitespace)
            .to_owned();
        if text.is_empty() {
            return None;
        }

        if let Some(colon) = text.find(':') {
            if text[..colon].to_lowercase() == "authorization" {
                text = text[colon + 1..]
                    .trim_matches(char::is_whitespace)
                    .to_owned();
            }
        }
        if text.to_lowercase().starts_with("bearer ") {
            text = text
                .chars()
                .skip(7)
                .collect::<String>()
                .trim_matches(char::is_whitespace)
                .to_owned();
        }

        let parts: Vec<&str> = text.split_whitespace().collect();
        let token = (*parts.first()?).to_owned();
        if token.is_empty() {
            return None;
        }
        let organization = parts.get(1).and_then(|raw| normalize(raw));
        Some(Self {
            token,
            organization,
        })
    }

    fn internal_id(&self) -> Option<String> {
        self.organization
            .as_deref()
            .and_then(|organization| organization.strip_prefix("organizations/"))
            .map(str::to_owned)
    }

    fn paths(&self) -> Vec<String> {
        let Some(organization) = &self.organization else {
            return vec![];
        };
        let mut paths = vec![organization.clone()];
        if let Some(internal_id) = self.internal_id() {
            paths.insert(0, internal_id);
        }
        if let Some(slug) = organization.strip_prefix("org/") {
            paths.push(slug.to_owned());
            if is_internal_id(slug) {
                paths.push(format!("organizations/{slug}"));
            }
        }
        let mut seen = HashSet::new();
        paths.retain(|path| seen.insert(path.clone()));
        paths
            .into_iter()
            .map(|path| format!("{path}/billing/quota/usage"))
            .collect()
    }

    fn endpoint_scope(&self) -> UsageScope {
        UsageScope {
            route: UsageRoute::Endpoint,
            organization: self.organization.clone(),
            identity: Some(profile_http::fingerprint(&self.token)),
        }
    }

    fn live_scope(&self, ctx: &FetchContext<'_>) -> UsageScope {
        let mut scope = self.endpoint_scope();
        if let Some(id) = ctx.settings.get("accountID").and_then(Value::as_str) {
            scope.identity = Some(id.to_owned());
        }
        scope
    }
}

/// `Credential(storage:)` on the Mac: a session and its organization, out of
/// what the site keeps in `localStorage`.
pub(crate) fn from_storage(values: &BTreeMap<String, String>) -> Option<Live> {
    let (token, account_id) = stored_session(values)?;
    let organization = normalize(&stored_organization(values)?)?;
    // Written as it would be pasted, so it must read back as the same two.
    let whole = !token.contains(char::is_whitespace) && !organization.contains(char::is_whitespace);
    whole.then(|| Live {
        credential: format!("{token} {organization}"),
        account_id,
    })
}

fn stored_object(value: &str) -> Option<serde_json::Map<String, Value>> {
    serde_json::from_str(value).ok()
}

/// The token and its user from one object, not two searches that could return
/// different accounts' halves.
fn stored_session(values: &BTreeMap<String, String>) -> Option<(String, Option<String>)> {
    const SHORTEST: usize = 20;
    let session = |value: &str, name: &str, start: &str| {
        let object = stored_object(value)?;
        let text = |name: &str| object.get(name)?.as_str().map(str::to_owned);
        let token =
            text(name).filter(|token| token.starts_with(start) && token.len() > SHORTEST)?;
        Some((token, text("userId")))
    };
    let mut others: Vec<&String> = values.values().collect();
    others.sort();
    values
        .get("auth1_session")
        .and_then(|value| session(value, "token", "auth1_"))
        .or_else(|| {
            let flat = unquoted(values.get("devin_auth1_token")?)?;
            (flat.len() > SHORTEST).then_some((flat, None))
        })
        .or_else(|| {
            others
                .iter()
                .find_map(|value| session(value, "token", "auth1_"))
        })
        .or_else(|| {
            others
                .iter()
                .find_map(|value| session(value, "access_token", ""))
        })
}

/// The key's suffix is the external name and often the text `null`, so the
/// value is read, not the name.
fn stored_organization(values: &BTreeMap<String, String>) -> Option<String> {
    values
        .iter()
        .filter(|(key, _)| key.starts_with("last-internal-org-for-external-org-v1-"))
        .filter_map(|(_, value)| unquoted(value))
        .find(|id| is_internal_id(id))
        .or_else(|| unquoted(values.get("devin_primary_org_id")?))
        .or_else(|| {
            // What pages fall back to; the first is the one they open.
            values
                .iter()
                .filter(|(key, _)| key.starts_with("known-org-ids"))
                .find_map(|(_, value)| {
                    serde_json::from_str::<Vec<String>>(value)
                        .ok()?
                        .into_iter()
                        .find(|id| is_internal_id(id))
                })
        })
}

/// A page may have kept JSON text rather than bare text.
fn unquoted(value: &str) -> Option<String> {
    let value = value.trim();
    let value = serde_json::from_str::<String>(value).unwrap_or_else(|_| value.to_owned());
    (!value.is_empty()).then_some(value)
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64().filter(|n| n.is_finite()),
        _ => None,
    }
}

fn epoch(number: f64) -> Option<Instant> {
    if !number.is_finite() || number <= 0. {
        return None;
    }
    let seconds = if number > 10_000_000_000. {
        number / 1000.
    } else {
        number
    };
    if !(1e-9..=8.2e12).contains(&seconds) {
        return None;
    }
    let mut whole = seconds.trunc() as i64;
    let mut nanos = ((seconds - seconds.trunc()) * 1_000_000_000.).round() as u32;
    if nanos >= 1_000_000_000 {
        whole = whole.checked_add(1)?;
        nanos = 0;
    }
    chrono::DateTime::from_timestamp(whole, nanos)
}

/// Default `ISO8601DateFormatter` options: no fractional seconds.
fn parse_iso8601(text: &str) -> Option<Instant> {
    if text.contains('.') {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn date(value: Option<&Value>) -> Option<Instant> {
    match value? {
        Value::String(text) => {
            if let Some(date) = parse_iso8601(text) {
                return Some(date);
            }
            text.parse::<f64>().ok().and_then(epoch)
        }
        other => number(Some(other)).and_then(epoch),
    }
}

/// The live endpoint's reply: percentages are what was used, snake case.
#[derive(Debug, PartialEq)]
struct Reply {
    plan_name: Option<String>,
    daily_used_percent: Option<f64>,
    weekly_used_percent: Option<f64>,
    daily_reset_at: Option<Instant>,
    weekly_reset_at: Option<Instant>,
    hide_daily_quota: bool,
    hide_weekly_quota: bool,
    overage_balance: Option<f64>,
    has_quota_allocation: bool,
}

impl Reply {
    fn parse(body: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(body).ok()?;
        let object = value.as_object()?;

        let plan_name = ["plan_name", "planName", "plan", "tier"]
            .into_iter()
            .find_map(|key| object.get(key).and_then(Value::as_str))
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        let daily_used_percent = number(object.get("daily_percentage"));
        let weekly_used_percent = number(object.get("weekly_percentage"));
        let daily_reset_at = date(object.get("daily_reset_at"));
        let weekly_reset_at = date(object.get("weekly_reset_at"));
        let hide_daily_quota = object
            .get("hide_daily_quota")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let hide_weekly_quota = object
            .get("hide_weekly_quota")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let has_quota_allocation = object
            .get("has_quota_allocation")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let overage_balance = number(object.get("overage_balance"))
            .or_else(|| number(object.get("overage_balance_cents")).map(|cents| cents / 100.));

        if daily_used_percent.is_none()
            && weekly_used_percent.is_none()
            && overage_balance.is_none()
        {
            return None;
        }
        Some(Self {
            plan_name,
            daily_used_percent,
            weekly_used_percent,
            daily_reset_at,
            weekly_reset_at,
            hide_daily_quota,
            hide_weekly_quota,
            overage_balance,
            has_quota_allocation,
        })
    }

    fn windows(&self) -> Vec<UsageWindow> {
        if !self.has_quota_allocation {
            return vec![];
        }
        let mut windows = vec![];
        if !self.hide_daily_quota {
            if let Some(used) = self.daily_used_percent {
                windows.push(UsageWindow::new(
                    "devin-daily",
                    Kind::Daily,
                    (used / 100.).clamp(0., 1.),
                    86_400,
                    self.daily_reset_at,
                ));
            }
        }
        if !self.hide_weekly_quota {
            if let Some(used) = self.weekly_used_percent {
                windows.push(UsageWindow::new(
                    "devin-weekly",
                    Kind::Weekly,
                    (used / 100.).clamp(0., 1.),
                    604_800,
                    self.weekly_reset_at,
                ));
            }
        }
        windows
    }
}

enum Fetch {
    Reply(Vec<u8>),
    Failed(Unavailability),
}

async fn get(ctx: &FetchContext<'_>, path: &str, credential: &Credential) -> Fetch {
    let mut request = pulse_platform::Request::get(format!("https://app.devin.ai/api/{path}"));
    request.headers.insert(
        "Authorization".into(),
        format!("Bearer {}", credential.token),
    );
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    if let Some(internal_id) = credential.internal_id() {
        request.headers.insert("x-cog-org-id".into(), internal_id);
    }
    let reply = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(_) => return Fetch::Failed(Unavailability::Unreachable),
    };
    match reply.status {
        200 => Fetch::Reply(reply.body),
        401 | 403 => Fetch::Failed(Unavailability::ApiKeyRefused),
        429 => Fetch::Failed(Unavailability::RateLimited),
        _ => Fetch::Failed(Unavailability::ServerError),
    }
}

async fn live(ctx: &FetchContext<'_>, credential: &Credential) -> ProviderUsage {
    let paths = credential.paths();
    if paths.is_empty() {
        return ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::DevinOrganizationMissing,
        );
    }
    let mut last_reason = Unavailability::Unreachable;
    for path in paths {
        match get(ctx, &path, credential).await {
            Fetch::Reply(data) => {
                let Some(reply) = Reply::parse(&data) else {
                    return ProviderUsage::unavailable(
                        ctx.account.clone(),
                        Unavailability::UnreadableReply,
                    );
                };
                let windows = reply.windows();
                if windows.is_empty() && reply.overage_balance.is_none() {
                    return ProviderUsage::unavailable(
                        ctx.account.clone(),
                        Unavailability::NoLimitsReported,
                    );
                }
                let now = ctx.env.clock.now();
                let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(now));
                usage.windows = windows;
                usage.plan = reply.plan_name;
                if reply.overage_balance.is_some() {
                    usage.has_balance = true;
                }
                return usage;
            }
            Fetch::Failed(reason) => {
                if reason != Unavailability::ServerError {
                    return ProviderUsage::unavailable(ctx.account.clone(), reason);
                }
                last_reason = reason;
            }
        }
    }
    ProviderUsage::unavailable(ctx.account.clone(), last_reason)
}

fn record_route(usage: &mut ProviderUsage, route: UsageRoute) {
    usage.origin = usage.reports_something().then_some(route);
    usage.attempts = vec![Attempt {
        route,
        state: usage.state,
        discarded_for_account_mismatch: false,
    }];
}

struct Plan {
    plan_name: Option<String>,
    account_id: Option<String>,
    daily_remaining_percent: Option<f64>,
    weekly_remaining_percent: Option<f64>,
    daily_reset_at_unix: Option<f64>,
    weekly_reset_at_unix: Option<f64>,
    hide_daily_quota: bool,
    hide_weekly_quota: bool,
    remaining_messages: Option<i64>,
    total_messages: Option<i64>,
    overage_balance_micros: Option<f64>,
    end_timestamp: Option<f64>,
}

fn plan_number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64().filter(|number| number.is_finite()),
        _ => None,
    }
}

fn int_from_double(value: f64) -> Option<i64> {
    if !value.is_finite() || value < i64::MIN as f64 || value > i64::MAX as f64 {
        return None;
    }
    Some(value.trunc() as i64)
}

fn account_id_from_key(key: &str) -> Option<String> {
    key.rsplit_once(':')
        .map(|(_, suffix)| suffix)
        .filter(|suffix| !suffix.is_empty())
        .map(str::to_owned)
}

impl Plan {
    fn parse(data: &[u8], account_id: Option<String>) -> Option<Self> {
        let value: Value = serde_json::from_slice(data).ok()?;
        let object = value.as_object()?;
        let plan_name = object
            .get("planName")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        Some(Self {
            plan_name,
            account_id,
            daily_remaining_percent: plan_number(object.get("dailyRemainingPercent")),
            weekly_remaining_percent: plan_number(object.get("weeklyRemainingPercent")),
            daily_reset_at_unix: plan_number(object.get("dailyResetAtUnix")),
            weekly_reset_at_unix: plan_number(object.get("weeklyResetAtUnix")),
            hide_daily_quota: matches!(object.get("hideDailyQuota"), Some(Value::Bool(true))),
            hide_weekly_quota: matches!(object.get("hideWeeklyQuota"), Some(Value::Bool(true))),
            remaining_messages: plan_number(object.get("remainingMessages"))
                .and_then(int_from_double),
            total_messages: plan_number(object.get("totalMessages")).and_then(int_from_double),
            overage_balance_micros: plan_number(object.get("overageBalanceMicros")),
            end_timestamp: plan_number(object.get("endTimestamp")),
        })
    }

    fn overage_balance(&self) -> Option<f64> {
        self.overage_balance_micros
            .map(|micros| micros / 1_000_000.0)
    }
}

fn open_database(bytes: &[u8]) -> Option<Connection> {
    if !bytes.starts_with(b"SQLite format 3\0") {
        return None;
    }
    // An image cannot be opened in WAL mode, only as a plain database.
    let mut bytes = bytes.to_vec();
    if let Some(mode) = bytes.get_mut(18..20) {
        mode.fill(1);
    }
    let mut database = Connection::open_in_memory().ok()?;
    database
        .deserialize_read_exact("main", bytes.as_slice(), bytes.len(), true)
        .ok()?;
    database
        .execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;")
        .ok()?;
    Some(database)
}

fn rows(database: &Connection, pattern: &str) -> Vec<(String, String)> {
    let Ok(mut statement) = database.prepare("SELECT key, value FROM ItemTable WHERE key LIKE ?1")
    else {
        return vec![];
    };
    let Ok(mapped) = statement.query_map([pattern], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, Option<String>>(1)?,
        ))
    }) else {
        return vec![];
    };
    let mut values = vec![];
    for row in mapped {
        if let Ok((Some(key), Some(value))) = row {
            values.push((key, value));
        }
    }
    values
}

fn plan_from_files(files: &dyn Files, path: &Path) -> Option<Plan> {
    let bytes = files.read(path)?;
    let database = open_database(&bytes)?;
    let patterns = [
        "windsurf.reactSettings.cachedPlanInfoData%",
        "windsurf.settings.cachedPlanInfo%",
    ];
    for pattern in patterns {
        let mut found: Vec<Plan> = rows(&database, pattern)
            .into_iter()
            .filter_map(|(key, value)| Plan::parse(value.as_bytes(), account_id_from_key(&key)))
            .collect();
        if !found.is_empty() {
            let mut best: Option<Plan> = None;
            for plan in found.drain(..) {
                let replace = match &best {
                    None => true,
                    Some(current) => {
                        current.end_timestamp.unwrap_or(0.0) < plan.end_timestamp.unwrap_or(0.0)
                    }
                };
                if replace {
                    best = Some(plan);
                }
            }
            return best;
        }
    }
    None
}

fn instant_from_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let millis = (seconds * 1000.0).round();
    if !millis.is_finite() || millis < i64::MIN as f64 || millis > i64::MAX as f64 {
        return None;
    }
    chrono::DateTime::from_timestamp_millis(millis as i64)
}

fn plan_window(
    id: &str,
    kind: Kind,
    seconds: i64,
    remaining_percent: Option<f64>,
    reset_at: Option<f64>,
) -> Option<UsageWindow> {
    let remaining_percent = remaining_percent?;
    let used = (1.0 - remaining_percent / 100.0).clamp(0.0, 1.0);
    let reset = reset_at.and_then(instant_from_seconds);
    Some(UsageWindow::new(id, kind, used, seconds, reset))
}

fn plan_windows(plan: &Plan) -> Vec<UsageWindow> {
    let mut windows = vec![];
    if !plan.hide_daily_quota {
        if let Some(window) = plan_window(
            "devin-daily",
            Kind::Daily,
            86_400,
            plan.daily_remaining_percent,
            plan.daily_reset_at_unix,
        ) {
            windows.push(window);
        }
    }
    if !plan.hide_weekly_quota {
        if let Some(window) = plan_window(
            "devin-weekly",
            Kind::Weekly,
            604_800,
            plan.weekly_remaining_percent,
            plan.weekly_reset_at_unix,
        ) {
            windows.push(window);
        }
    }
    if let (Some(total), Some(remaining)) = (plan.total_messages, plan.remaining_messages) {
        if total > 0 && remaining >= 0 {
            let used = ((total as f64 - remaining as f64) / total as f64).clamp(0.0, 1.0);
            let mut window =
                UsageWindow::new("devin-messages", Kind::Messages, used, 2_592_000, None);
            window.reports_length = false;
            windows.push(window);
        }
    }
    windows
}

fn app_cache_reading(
    account: pulse_model::AccountKey,
    plan: &Plan,
    launched_at: Option<Instant>,
    now: Instant,
) -> ProviderUsage {
    use Unavailability::*;
    let Some(launched_at) = launched_at else {
        return ProviderUsage::unavailable(account, DevinPlanUnread);
    };
    if launched_at > now || now - launched_at > chrono::TimeDelta::hours(24) {
        return ProviderUsage::unavailable(account, DevinPlanUnread);
    }
    let windows: Vec<UsageWindow> = plan_windows(plan)
        .into_iter()
        .filter(|window| window.resets_at.is_none_or(|reset| reset > now))
        .collect();
    let balance = plan.overage_balance();
    if windows.is_empty() && balance.is_none() {
        return ProviderUsage::unavailable(account, NoLimitsReported);
    }
    let state = if now - launched_at <= chrono::TimeDelta::seconds(600) {
        State::Live
    } else {
        State::Stale
    };
    let mut usage = ProviderUsage::new(account, state, Some(launched_at));
    usage.windows = windows;
    usage.plan = plan.plan_name.clone();
    usage.has_balance = balance.is_some();
    usage.source_scope = Some(UsageScope {
        route: UsageRoute::AppCache,
        organization: None,
        identity: plan.account_id.clone(),
    });
    usage
}

fn default_support_directory(ctx: &FetchContext<'_>) -> Option<PathBuf> {
    let paths = ctx.env.paths.as_ref();
    let support = paths.roaming_data().map_or_else(
        || paths.home().join("Library/Application Support"),
        Path::to_owned,
    );
    let mut best: Option<(PathBuf, Option<Instant>)> = None;
    for name in ["Devin", "Windsurf"] {
        let directory = support.join(name);
        let database = directory
            .join("User")
            .join("globalStorage")
            .join("state.vscdb");
        if !ctx.env.files.exists(&database) {
            continue;
        }
        let modified = ctx.env.files.modified(&directory);
        let replace = match &best {
            None => true,
            Some((_, current)) => {
                let current = current.unwrap_or(chrono::DateTime::<Utc>::MIN_UTC);
                let candidate = modified.unwrap_or(chrono::DateTime::<Utc>::MIN_UTC);
                current < candidate
            }
        };
        if replace {
            best = Some((directory, modified));
        }
    }
    best.map(|(directory, _)| directory)
}

fn launch_stamp(clock: &dyn Clock, name: &str) -> Option<Instant> {
    if name.len() != 15 || !name.is_ascii() {
        return None;
    }
    let (date_part, time_part) = name.split_once('T')?;
    if date_part.len() != 8
        || time_part.len() != 6
        || !date_part.bytes().all(|byte| byte.is_ascii_digit())
        || !time_part.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let year = date_part.get(0..4)?.parse::<i32>().ok()?;
    let month = date_part.get(4..6)?.parse::<u32>().ok()?;
    let day = date_part.get(6..8)?.parse::<u32>().ok()?;
    let hour = time_part.get(0..2)?.parse::<u32>().ok()?;
    let minute = time_part.get(2..4)?.parse::<u32>().ok()?;
    let second = time_part.get(4..6)?.parse::<u32>().ok()?;
    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    let time = NaiveTime::from_hms_opt(hour, minute, second)?;
    let naive = date.and_time(time);
    if naive.format("%Y%m%dT%H%M%S").to_string() != name {
        return None;
    }
    clock.local_instant(naive)
}

fn last_launch(ctx: &FetchContext<'_>, support: &Path) -> Option<Instant> {
    let logs = support.join("logs");
    let mut latest: Option<Instant> = None;
    for entry in ctx.env.files.list(&logs) {
        if ctx.env.files.is_file(&entry) {
            continue;
        }
        let Some(name) = entry.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(at) = launch_stamp(ctx.env.clock.as_ref(), name) else {
            continue;
        };
        if latest.is_none_or(|current| at > current) {
            latest = Some(at);
        }
    }
    latest
}

fn app_cache(ctx: &FetchContext<'_>) -> ProviderUsage {
    use Unavailability::*;
    let Some(support) = default_support_directory(ctx) else {
        return ProviderUsage::unavailable(ctx.account.clone(), DevinAppMissing);
    };
    let database = support
        .join("User")
        .join("globalStorage")
        .join("state.vscdb");
    let Some(plan) = plan_from_files(ctx.env.files.as_ref(), &database) else {
        return ProviderUsage::unavailable(ctx.account.clone(), DevinPlanUnread);
    };
    let launched_at = last_launch(ctx, &support);
    app_cache_reading(ctx.account.clone(), &plan, launched_at, ctx.env.clock.now())
}

#[async_trait]
impl UsageProvider for Devin {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let credential = if ctx.source == UsageSource::Tooling {
            None
        } else {
            Credential::pasted(ctx.credential.as_deref())
        };
        match ctx.source {
            UsageSource::Endpoint => {
                let Some(credential) = credential else {
                    let mut usage =
                        ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
                    record_route(&mut usage, UsageRoute::Endpoint);
                    return usage;
                };
                let mut usage = live(&ctx, &credential).await;
                usage.source_scope = Some(credential.live_scope(&ctx));
                record_route(&mut usage, UsageRoute::Endpoint);
                usage
            }
            UsageSource::Tooling => {
                let mut usage = app_cache(&ctx);
                record_route(&mut usage, UsageRoute::AppCache);
                usage
            }
            _ => match credential {
                Some(credential) => {
                    let mut usage = live(&ctx, &credential).await;
                    usage.source_scope = Some(credential.live_scope(&ctx));
                    record_route(&mut usage, UsageRoute::Endpoint);
                    usage
                }
                None => {
                    let mut usage = app_cache(&ctx);
                    record_route(&mut usage, UsageRoute::AppCache);
                    usage
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    // DevinParsingTests.credentialAcceptsWhatPeopleActuallyCopy
    #[test]
    fn credential_parsing() {
        let header = Credential::pasted(Some("Authorization: Bearer eyJabc my-team")).unwrap();
        assert_eq!(header.token, "eyJabc");
        assert_eq!(header.organization.as_deref(), Some("org/my-team"));

        let bare = Credential::pasted(Some("  eyJabc\torg_1a2b3c ")).unwrap();
        assert_eq!(bare.token, "eyJabc");
        assert_eq!(
            bare.organization.as_deref(),
            Some("organizations/org_1a2b3c")
        );
        assert_eq!(bare.internal_id().as_deref(), Some("org_1a2b3c"));

        let url = Credential::pasted(Some(
            "eyJabc https://app.devin.ai/org/my-team/settings/billing",
        ))
        .unwrap();
        assert_eq!(url.organization.as_deref(), Some("org/my-team"));
        assert_eq!(url.internal_id(), None);
    }

    // DevinBrowserSessionTests
    #[test]
    fn a_browser_s_session_is_one_account_s() {
        let values = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect()
        };
        let session = r#"{"token":"auth1_made-up-token-0001","userId":"user-1"}"#;
        let slug = "last-internal-org-for-external-org-v1-null";
        let found = from_storage(&values(&[
            ("auth1_session", session),
            ("devin_auth1_token", "another-made-up-token-000"),
            (slug, "\"org-aaa\""),
            ("devin_primary_org_id", "org-bbb"),
        ]))
        .unwrap();
        assert_eq!(
            found.credential,
            "auth1_made-up-token-0001 organizations/org-aaa"
        );
        assert_eq!(found.account_id.as_deref(), Some("user-1"));
        let read = Credential::pasted(Some(&found.credential)).unwrap();
        assert_eq!(read.internal_id().as_deref(), Some("org-aaa"));

        let older = from_storage(&values(&[
            ("devin_auth1_token", "another-made-up-token-000"),
            ("devin_primary_org_id", "org-bbb"),
        ]))
        .unwrap();
        assert_eq!(
            older.credential,
            "another-made-up-token-000 organizations/org-bbb"
        );
        assert_eq!(older.account_id, None);

        let known = from_storage(&values(&[
            ("somewhere", session),
            (slug, "null"),
            ("known-org-ids-v2", r#"["x","org-ccc"]"#),
        ]))
        .unwrap();
        assert!(known.credential.ends_with(" organizations/org-ccc"));

        // Half a session is none.
        assert!(from_storage(&values(&[("auth1_session", session)])).is_none());
        assert!(from_storage(&values(&[(slug, "org-aaa")])).is_none());
        let short = values(&[("devin_auth1_token", "short"), (slug, "org-aaa")]);
        assert!(from_storage(&short).is_none());
    }

    // DevinParsingTests.organizationIsSeparateFromTheToken
    #[test]
    fn organization_is_separate() {
        let token = Credential::pasted(Some("eyJabc")).unwrap();
        assert_eq!(token.organization, None);
        assert!(token.paths().is_empty());
        assert_eq!(Credential::pasted(Some("   ")), None);
        assert_eq!(Credential::pasted(None), None);
    }

    // DevinParsingTests.candidatePathsAreOrderedAndUnique
    #[test]
    fn candidate_paths() {
        let slug = Credential::pasted(Some("eyJabc my-team")).unwrap();
        assert_eq!(
            slug.paths(),
            vec![
                "org/my-team/billing/quota/usage",
                "my-team/billing/quota/usage"
            ]
        );
        let id = Credential::pasted(Some("eyJabc org_1a2b3c")).unwrap();
        assert_eq!(
            id.paths(),
            vec![
                "org_1a2b3c/billing/quota/usage",
                "organizations/org_1a2b3c/billing/quota/usage"
            ]
        );
    }

    // DevinAccountMixingTests.endpointScopeCarriesOrganization, pastedCredentialScope
    #[test]
    fn endpoint_scope() {
        let credential = Credential::pasted(Some("auth1_test-token-0001 org_aaa")).unwrap();
        let scope = credential.endpoint_scope();
        assert_eq!(scope.organization.as_deref(), Some("organizations/org_aaa"));
        assert_eq!(
            scope.identity.as_deref(),
            Some(profile_http::fingerprint("auth1_test-token-0001").as_str())
        );
        assert!(!scope.identity.unwrap().starts_with("auth1_"));
    }

    // DevinParsingTests.endpointPercentagesAreNotInverted
    #[test]
    fn endpoint_percentages() {
        let reply = Reply::parse(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/devin-quota-usage.json"
        ))
        .unwrap();
        let windows = reply.windows();
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["devin-daily", "devin-weekly"]
        );
        assert!((windows[0].used_fraction - 0.02).abs() < 1e-4);
        assert!((windows[1].used_fraction - 0.01).abs() < 1e-4);
        assert_eq!(
            windows[0].resets_at,
            Instant::from_timestamp(1_789_372_800, 0)
        );
        assert_eq!(
            windows[1].resets_at,
            Instant::from_timestamp(1_789_891_200, 0)
        );
        assert_eq!(reply.plan_name, None);
    }

    // DevinParsingTests.noQuotaAllocationDrawsNothing
    #[test]
    fn no_quota_allocation() {
        let reply = Reply::parse(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/devin-quota-no-allocation.json"
        ))
        .unwrap();
        assert!(!reply.has_quota_allocation);
        assert!(reply.windows().is_empty());
    }

    // DevinParsingTests.endpointHandlesTheNovemberShape
    #[test]
    fn november_shape() {
        let reply = Reply::parse(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/devin-usage-2026-11.json"
        ))
        .unwrap();
        assert_eq!(reply.plan_name, None);
        assert_eq!(reply.overage_balance, Some(0.));
        let windows = reply.windows();
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["devin-weekly"]
        );
        assert_eq!(windows[0].kind, Kind::Weekly);
        assert!((windows[0].used_fraction - 0.01).abs() < 1e-4);
        assert_eq!(windows[0].resets_at, parse_iso8601("2026-11-15T08:00:00Z"));
    }

    // DevinParsingTests.endpointHandlesTheOtherShapes
    #[test]
    fn other_shapes() {
        let reply = Reply::parse(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/devin-quota-hidden.json"
        ))
        .unwrap();
        assert_eq!(reply.overage_balance, Some(2.5));
        assert_eq!(
            reply.weekly_reset_at,
            Instant::from_timestamp(1_789_891_200, 0)
        );
        let windows = reply.windows();
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["devin-weekly"]
        );
    }

    // DevinParsingTests.anUnrelatedReplyIsRefused
    #[test]
    fn unrelated_reply() {
        assert_eq!(Reply::parse(br#"{"detail":"Not Found"}"#), None);
        assert_eq!(Reply::parse(b"<html>"), None);
    }
    fn devin_account() -> pulse_model::AccountKey {
        pulse_model::AccountKey::primary(ProviderId::Devin)
    }

    fn snapshot_reading(
        json: &str,
        launched_at: Option<Instant>,
        now: Instant,
        account_id: Option<&str>,
    ) -> ProviderUsage {
        let plan = Plan::parse(json.as_bytes(), account_id.map(str::to_owned)).unwrap();
        app_cache_reading(devin_account(), &plan, launched_at, now)
    }

    // DevinParsingTests.paidPlanReportsBothWindows, negativeMessageCountersAreNotAnAllowance,
    // overageBalanceIsScaled, freePlanReportsMessages, hiddenDailyQuotaIsDropped.
    #[test]
    fn paid_free_and_hidden_windows() {
        let paid = Plan::parse(
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/devin-pro.json"),
            None,
        )
        .unwrap();
        let windows = plan_windows(&paid);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].id, "devin-daily");
        assert!((windows[0].used_fraction - 0.02).abs() < 0.0001);
        assert_eq!(windows[0].kind, Kind::Daily);
        assert_eq!(windows[0].window_seconds, 86_400);
        assert_eq!(
            windows[0].resets_at,
            Instant::from_timestamp(1_789_372_800, 0)
        );
        assert!(windows[0].reports_length && windows[0].estimate.is_none());
        assert_eq!(windows[1].id, "devin-weekly");
        assert!((windows[1].used_fraction - 0.01).abs() < 0.0001);
        assert_eq!(windows[1].window_seconds, 604_800);
        assert!(windows.iter().all(|w| w.kind != Kind::Messages));
        assert_eq!(paid.overage_balance(), Some(10.));
        let free = Plan::parse(
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/devin-free.json"),
            None,
        )
        .unwrap();
        let messages = plan_windows(&free)
            .into_iter()
            .find(|w| w.kind == Kind::Messages)
            .unwrap();
        assert!((messages.used_fraction - 0.3).abs() < 0.0001);
        assert!(!messages.reports_length && messages.resets_at.is_none());
        let hidden = Plan::parse(
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/devin-hidden-daily.json"),
            None,
        )
        .unwrap();
        let windows = plan_windows(&hidden);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, "devin-weekly");
        assert!((windows[0].used_fraction - 0.58).abs() < 0.0001);
    }

    // DevinSnapshotTests.freshSnapshotIsLive, olderSnapshotIsStale,
    // resetWindowIsDropped, unreliableStampsAreRefused, balanceOnlyPlanAges,
    // everythingResetIsNoLimits
    #[test]
    fn saved_plan_reading() {
        let before_resets = Instant::from_timestamp(1_789_000_000, 0).unwrap();
        let daily_reset = Instant::from_timestamp(1_789_372_800, 0).unwrap();
        let paid = r#"{"planName":"Pro","dailyRemainingPercent":98,"weeklyRemainingPercent":99,
         "dailyResetAtUnix":1789372800,"weeklyResetAtUnix":1789891200,
         "overageBalanceMicros":10000000}"#;
        let fresh = snapshot_reading(
            paid,
            Some(before_resets - chrono::TimeDelta::seconds(60)),
            before_resets,
            Some("user-current"),
        );
        assert_eq!(fresh.state, State::Live);
        assert_eq!(
            fresh
                .windows
                .iter()
                .map(|w| w.id.as_str())
                .collect::<Vec<_>>(),
            vec!["devin-daily", "devin-weekly"]
        );
        assert!(
            fresh.source_scope
                == Some(UsageScope {
                    route: UsageRoute::AppCache,
                    organization: None,
                    identity: Some("user-current".into()),
                })
        );
        assert!(fresh.requires_scope_match());

        let launched = before_resets - chrono::TimeDelta::hours(3);
        let older = snapshot_reading(paid, Some(launched), before_resets, Some("user-current"));
        assert_eq!(older.state, State::Stale);
        assert_eq!(older.observed_at, Some(launched));

        let now = daily_reset + chrono::TimeDelta::hours(1);
        let dropped = snapshot_reading(
            paid,
            Some(now - chrono::TimeDelta::hours(1)),
            now,
            Some("user-current"),
        );
        assert_eq!(
            dropped
                .windows
                .iter()
                .map(|w| w.id.as_str())
                .collect::<Vec<_>>(),
            vec!["devin-weekly"]
        );
        assert_eq!(dropped.state, State::Stale);

        for launched_at in [
            None,
            Some(before_resets + chrono::TimeDelta::seconds(60)),
            Some(before_resets - chrono::TimeDelta::hours(25)),
        ] {
            let refused = snapshot_reading(paid, launched_at, before_resets, Some("user-current"));
            assert_eq!(
                refused.state,
                State::Unavailable {
                    reason: Unavailability::DevinPlanUnread
                }
            );
        }

        let balance_only = r#"{"planName":"Pro","overageBalanceMicros":10000000}"#;
        let fresh_balance = snapshot_reading(
            balance_only,
            Some(before_resets - chrono::TimeDelta::seconds(60)),
            before_resets,
            None,
        );
        assert!(fresh_balance.windows.is_empty());
        assert!(fresh_balance.has_balance);
        assert_eq!(fresh_balance.state, State::Live);
        let aging = snapshot_reading(
            balance_only,
            Some(before_resets - chrono::TimeDelta::hours(1)),
            before_resets,
            None,
        );
        assert_eq!(aging.state, State::Stale);
        for launched_at in [None, Some(before_resets - chrono::TimeDelta::hours(25))] {
            assert_eq!(
                snapshot_reading(balance_only, launched_at, before_resets, None).state,
                State::Unavailable {
                    reason: Unavailability::DevinPlanUnread
                }
            );
        }

        let now = daily_reset + chrono::TimeDelta::hours(2);
        let reset = snapshot_reading(
            r#"{"planName":"Free","dailyRemainingPercent":50,"dailyResetAtUnix":1789372800}"#,
            Some(now - chrono::TimeDelta::hours(1)),
            now,
            None,
        );
        assert_eq!(
            reset.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // DevinSnapshotTests.unrecognizedLogEntriesAreNotLaunches, DevinParsingTests.launchStampIsReadFromTheName
    #[test]
    fn launch_stamps() {
        let clock = pulse_platform::replay::FixedClock::new(Instant::UNIX_EPOCH);
        assert_eq!(
            launch_stamp(&clock, "20260914T092003"),
            Some("2026-09-14T09:20:03Z".parse().unwrap())
        );
        assert_eq!(launch_stamp(&clock, "20260914T092003.log"), None);
        assert_eq!(launch_stamp(&clock, "window1"), None);
        assert_eq!(launch_stamp(&clock, "20260230T000000"), None);
        assert_eq!(launch_stamp(&clock, "20261301T000000"), None);
        let at = Instant::from_timestamp(1_789_000_000, 0).unwrap();
        let name = at.format("%Y%m%dT%H%M%S").to_string();
        assert_eq!(launch_stamp(&clock, &name), Some(at));
    }

    // DevinSnapshotTests.toolingRouteReadsTheLaunchStamp, DevinParsingTests.theLongestRunningPlanIsChosen
    #[tokio::test]
    async fn tooling_route_reads_launch_stamp() {
        let before_resets = Instant::from_timestamp(1_789_000_000, 0).unwrap();
        let launch = before_resets - chrono::TimeDelta::hours(3);
        let name = launch.format("%Y%m%dT%H%M%S").to_string();
        let home = PathBuf::from("/home/user");
        let support = home
            .join("Library")
            .join("Application Support")
            .join("Devin");
        let database = support
            .join("User")
            .join("globalStorage")
            .join("state.vscdb");
        let db_bytes =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/devin-state.vscdb").to_vec();
        let marker = support.join("logs").join(&name).join("main.log");
        let mut files = pulse_platform::replay::MemoryFiles::default();
        files.0.insert(database, (db_bytes, before_resets));
        files.0.insert(marker, (b"x".to_vec(), before_resets));
        let mut env = pulse_platform::replay::offline(home, before_resets);
        env.files = Arc::new(files);
        let chosen = plan_from_files(
            env.files.as_ref(),
            &support.join("User/globalStorage/state.vscdb"),
        )
        .unwrap();
        assert_eq!(chosen.plan_name.as_deref(), Some("Pro"));
        assert_eq!(chosen.overage_balance(), Some(10.));
        let settings = serde_json::Map::new();
        let ctx = FetchContext {
            account: devin_account(),
            credential: None,
            server_address: None,
            site: None,
            source: UsageSource::Tooling,
            settings: &settings,
            env: &env,
        };
        let usage = Devin.fetch(ctx).await;
        assert_eq!(usage.state, State::Stale);
        assert_eq!(usage.plan.as_deref(), Some("Pro"));
        assert_eq!(
            usage
                .source_scope
                .as_ref()
                .and_then(|scope| scope.identity.as_deref()),
            Some("user-current")
        );
        assert_eq!(usage.attempts.len(), 1);
        assert_eq!(usage.attempts[0].route, UsageRoute::AppCache);
        assert_eq!(usage.attempts[0].state, State::Stale);
    }
}

use super::volcengine::hmac_sha256;
use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use pulse_platform::{Headers, Request, Response};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

pub struct XiaomiMiMo;

static META: ProviderMeta = ProviderMeta {
    id: ProviderId::XiaomiMiMo,
    display_name: "Xiaomi Coding Plan",
    billing: Billing::Subscription,
    icon_resource: "xiaomimimo",
    credential: Credential::SessionCookie {
        host: "mimo.mi.com",
        cookies: &[
            "mimo-mi-st_serviceToken",
            "mimo-mi-st_ph",
            "mimo-mi-st_slh",
            "userId",
        ],
    },
    brand_colour: Some(0xFF6900),
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "xiaomi-coding-plan",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const BASE: &str = "https://mimo.mi.com/platform/api/v1";
/// The site is served under `/platform`; the console strips this prefix from
/// the path before signing.
const DEPLOYMENT_PREFIX: &str = "/platform";
const ORIGIN: &str = "https://mimo.mi.com";
/// Also the page the console fetches from, so the `Referer` is true.
pub(crate) const CONSOLE: &str = "https://mimo.mi.com/platform/console/plan-manage";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    MissingCookie,
    InvalidCookie,
    SessionExpired,
    UnreadableReply,
    RateLimited,
    ServerError,
    Unreachable,
}

impl Failure {
    fn reason(self) -> Unavailability {
        match self {
            Self::MissingCookie | Self::InvalidCookie => Unavailability::XiaomiSessionMissing,
            Self::SessionExpired => Unavailability::XiaomiSessionExpired,
            Self::UnreadableReply => Unavailability::UnreadableReply,
            Self::RateLimited => Unavailability::RateLimited,
            Self::ServerError => Unavailability::ServerError,
            Self::Unreachable => Unavailability::Unreachable,
        }
    }
    fn rank(self) -> u8 {
        match self {
            Self::SessionExpired | Self::MissingCookie | Self::InvalidCookie => 3,
            Self::RateLimited | Self::ServerError => 2,
            Self::Unreachable => 1,
            Self::UnreadableReply => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Plan {
    used: i64,
    limit: i64,
    period_end: Option<Instant>,
    code: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    plan: Option<Plan>,
    balance: Option<(f64, String)>,
}

const REQUIRED: [&str; 1] = ["mimo-mi-st_serviceToken"];
/// Carried, not required. Whether the API answers without `userId` is
/// unverified, so its absence is left for the server to refuse.
const OPTIONAL: [&str; 3] = ["mimo-mi-st_ph", "mimo-mi-st_slh", "userId"];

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

#[derive(Deserialize)]
struct Envelope {
    code: i64,
}

#[derive(Deserialize)]
struct PlanDetail {
    code: i64,
    data: Option<PlanDetailBody>,
}
#[derive(Deserialize)]
struct PlanDetailBody {
    #[serde(rename = "planCode")]
    plan_code: Option<String>,
    #[serde(rename = "currentPeriodEnd")]
    current_period_end: Option<String>,
    expired: Option<bool>,
}

#[derive(Deserialize)]
struct PlanUsage {
    code: i64,
    data: Option<PlanUsageBody>,
}
#[derive(Deserialize)]
struct PlanUsageBody {
    #[serde(rename = "monthUsage")]
    month_usage: Option<MonthUsage>,
}
#[derive(Deserialize)]
struct MonthUsage {
    items: Vec<Item>,
}
#[derive(Deserialize)]
struct Item {
    #[allow(dead_code)]
    name: Option<String>,
    used: i64,
    limit: i64,
}

#[derive(Deserialize)]
struct Balance {
    code: i64,
    data: Option<BalanceBody>,
}
#[derive(Deserialize)]
struct BalanceBody {
    balance: String,
    currency: String,
}

fn date(from: &str) -> Option<Instant> {
    NaiveDateTime::parse_from_str(from, "%Y-%m-%d %H:%M:%S")
        .ok()
        .map(|naive| DateTime::from_naive_utc_and_offset(naive, Utc))
}

fn refusal(data: &[u8]) -> Option<Failure> {
    let envelope: Envelope = serde_json::from_slice(data).ok()?;
    match envelope.code {
        0 => None,
        401 | 403 => Some(Failure::SessionExpired),
        _ => None,
    }
}

fn says_no_plan(detail: Option<&[u8]>, usage: Option<&[u8]>) -> bool {
    if let Some(detail) = detail {
        if let Ok(payload) = serde_json::from_slice::<PlanDetail>(detail) {
            if payload.code == 0 && payload.data.and_then(|data| data.expired) == Some(true) {
                return true;
            }
        }
    }
    let Some(usage) = usage else {
        return false;
    };
    let Ok(payload) = serde_json::from_slice::<PlanUsage>(usage) else {
        return false;
    };
    if payload.code != 0 {
        return false;
    }
    let first_limit = payload
        .data
        .and_then(|data| data.month_usage)
        .and_then(|month| month.items.into_iter().next())
        .map(|item| item.limit);
    first_limit.is_none_or(|limit| limit <= 0)
}

fn plan_failure(usage: Option<&[u8]>) -> Failure {
    let Some(usage) = usage else {
        return Failure::UnreadableReply;
    };
    let Ok(envelope) = serde_json::from_slice::<Envelope>(usage) else {
        return Failure::UnreadableReply;
    };
    if envelope.code == 0 {
        Failure::UnreadableReply
    } else {
        Failure::ServerError
    }
}

fn parse_plan(detail: Option<&[u8]>, usage: Option<&[u8]>) -> Option<Plan> {
    let usage_payload = usage
        .and_then(|data| serde_json::from_slice::<PlanUsage>(data).ok())
        .filter(|payload| payload.code == 0);
    let item = usage_payload
        .and_then(|payload| payload.data)
        .and_then(|data| data.month_usage)
        .and_then(|month| month.items.into_iter().next())?;
    if item.limit <= 0 {
        return None;
    }
    let detail_payload = detail
        .and_then(|data| serde_json::from_slice::<PlanDetail>(data).ok())
        .filter(|payload| payload.code == 0)
        .and_then(|payload| payload.data);
    if detail_payload.as_ref().and_then(|body| body.expired) == Some(true) {
        return None;
    }
    Some(Plan {
        used: item.used,
        limit: item.limit,
        period_end: detail_payload
            .as_ref()
            .and_then(|body| body.current_period_end.as_deref())
            .and_then(date),
        code: detail_payload.and_then(|body| body.plan_code),
    })
}

fn parse_balance(data: &[u8]) -> Result<Option<(f64, String)>, ()> {
    let payload: Balance = serde_json::from_slice(data).map_err(|_| ())?;
    if payload.code != 0 {
        return Ok(None);
    }
    let Some(body) = payload.data else {
        return Ok(None);
    };
    let Ok(amount) = body.balance.parse::<f64>() else {
        return Ok(None);
    };
    let currency = trim_space(&body.currency);
    if currency.is_empty() {
        return Ok(None);
    }
    Ok(Some((amount, currency.to_owned())))
}

fn worst<'a>(errors: impl IntoIterator<Item = &'a Failure>) -> Failure {
    let mut chosen: Option<Failure> = None;
    for error in errors {
        match chosen {
            Some(current) if current.rank() >= error.rank() => {}
            _ => chosen = Some(*error),
        }
    }
    chosen.unwrap_or(Failure::Unreachable)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The signature covers the path the API sees, without the site's prefix.
fn signed_path(path: &str) -> &str {
    match path.strip_prefix(DEPLOYMENT_PREFIX) {
        Some("") => "/",
        Some(rest) if rest.starts_with('/') => rest,
        _ => path,
    }
}

/// `[METHOD, path, sorted query, body hash, timestamp]` on lines of their own:
/// what the console puts under `X-Sign`. The query is sorted as whole
/// `name=value` items. Nothing Pulse sends has a body, so its line is empty.
fn signing_string(url: &str, timestamp: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let path = rest.find('/').map_or("/", |at| &rest[at..]);
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let mut items: Vec<&str> = query.split('&').filter(|item| !item.is_empty()).collect();
    items.sort_unstable();
    format!(
        "GET\n{}\n{}\n\n{timestamp}",
        signed_path(path),
        items.join("&")
    )
}

fn signature(canonical: &str, key: &str) -> String {
    hex(&hmac_sha256(key.as_bytes(), canonical.as_bytes()))
}

/// The refusals the console's API sends in the body when a signature is not
/// accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SignRefusal {
    KeyMissing,
    SignMissing,
    SignInvalid,
    TimestampInvalid,
}

/// `code` first, then `message`, as the console's own client reads them. A
/// numeric `code` must not keep the message from being read.
fn sign_refusal(data: &[u8]) -> Option<SignRefusal> {
    let body: Value = serde_json::from_slice(data).ok()?;
    let text = |name: &str| body.get(name).and_then(Value::as_str);
    match text("code") {
        Some("SIGN_KEY_MISSING") => return Some(SignRefusal::KeyMissing),
        Some("SIGN_MISSING") => return Some(SignRefusal::SignMissing),
        Some("SIGN_INVALID") => return Some(SignRefusal::SignInvalid),
        Some("TIMESTAMP_INVALID") => return Some(SignRefusal::TimestampInvalid),
        _ => {}
    }
    match trim_space(text("message")?) {
        "签名密钥不存在或已过期" => Some(SignRefusal::KeyMissing),
        "缺少签名请求头" => Some(SignRefusal::SignMissing),
        "签名校验失败" => Some(SignRefusal::SignInvalid),
        "时间戳超出有效窗口" => Some(SignRefusal::TimestampInvalid),
        _ => None,
    }
}

/// What `/user/sign-key` hands out. Both numbers are seconds since 1970.
// No Debug: this signs for the session.
#[derive(Clone)]
struct SignKey {
    key: String,
    epoch: i64,
    expires_at: f64,
}

/// `{data: {signKey, epoch, expiresAt}}`, or the same body unwrapped, with
/// numbers or numeric strings.
fn parse_sign_key(data: &[u8]) -> Option<SignKey> {
    let envelope: Value = serde_json::from_slice(data).ok()?;
    let body = envelope
        .get("data")
        .filter(|data| data.is_object())
        .unwrap_or(&envelope);
    let number = |name: &str| {
        let value = body.get(name)?;
        value
            .as_f64()
            .or_else(|| value.as_str()?.parse().ok())
            .filter(|number: &f64| number.is_finite())
    };
    let key = body
        .get("signKey")?
        .as_str()
        .filter(|key| !key.is_empty())?;
    let epoch = number("epoch").filter(|epoch| *epoch > 0.)?;
    Some(SignKey {
        key: key.to_owned(),
        epoch: epoch as i64,
        expires_at: number("expiresAt").unwrap_or(epoch + 86_400.),
    })
}

/// Signs the console's requests the way its own frontend does. One key serves
/// the routes of a fetch, and the clock follows `x-server-time`.
struct Signer<'a> {
    ctx: &'a FetchContext<'a>,
    cookie: &'a str,
    key: Option<SignKey>,
    offset: f64,
}

impl Signer<'_> {
    fn now(&self) -> f64 {
        self.ctx.env.clock.now().timestamp_millis() as f64 / 1_000.
    }

    /// Milliseconds since 1970, or seconds from a server that answers those.
    fn note(&mut self, reply: &Response) {
        if let Some(value) = reply
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("x-server-time"))
            .and_then(|(_, raw)| raw.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.)
        {
            let seconds = if value > 1e12 { value / 1_000. } else { value };
            self.offset = seconds - self.now();
        }
    }

    async fn send(&self, url: String, signed: Headers) -> Result<Response, Failure> {
        let mut request = Request::get(url);
        request.timeout = std::time::Duration::from_secs(15);
        for (name, value) in [
            ("Accept", "application/json, text/plain, */*"),
            ("Cookie", self.cookie),
            ("Origin", ORIGIN),
            ("Referer", CONSOLE),
        ] {
            request.headers.insert(name.into(), value.into());
        }
        request.headers.extend(signed);
        let http = &self.ctx.env.http;
        http.send(request).await.map_err(|_| Failure::Unreachable)
    }

    async fn key(&mut self) -> Result<SignKey, Failure> {
        // By the server's clock, which is the one that expires it.
        if let Some(key) = &self.key
            && key.expires_at - self.now() - self.offset > 60.
        {
            return Ok(key.clone());
        }
        let reply = self
            .send(format!("{BASE}/user/sign-key"), Headers::new())
            .await?;
        answered(reply.status)?;
        // A session refused inside an HTTP 200, as on any other route.
        if let Some(refusal) = refusal(&reply.body) {
            return Err(refusal);
        }
        let key = parse_sign_key(&reply.body).ok_or(Failure::UnreadableReply)?;
        self.note(&reply);
        self.key = Some(key.clone());
        Ok(key)
    }

    /// A refused signature comes back in the body, under any status, so the
    /// body is read first. One retry re-reads the key or the clock.
    async fn get(&mut self, path: &str) -> Result<Vec<u8>, Failure> {
        let url = format!("{BASE}/{path}");
        let mut again = true;
        loop {
            let key = self.key().await?;
            let timestamp = ((self.now() + self.offset).floor() as i64).to_string();
            let signed = Headers::from([
                (
                    "X-Sign".into(),
                    signature(&signing_string(&url, &timestamp), &key.key),
                ),
                ("X-Timestamp".into(), timestamp),
                ("X-Key-Epoch".into(), key.epoch.to_string()),
            ]);
            let reply = self.send(url.clone(), signed).await?;
            self.note(&reply);
            match sign_refusal(&reply.body) {
                None => return answered(reply.status).map(|()| reply.body),
                // Not a sign-in problem, whatever the status says.
                Some(SignRefusal::SignInvalid) => return Err(Failure::UnreadableReply),
                Some(_) if !again => return Err(Failure::UnreadableReply),
                // `note` just moved the clock onto the server's.
                Some(SignRefusal::TimestampInvalid) => {}
                Some(_) => self.key = None,
            }
            again = false;
        }
    }
}

fn answered(status: u16) -> Result<(), Failure> {
    match status {
        200 => Ok(()),
        // An expired session redirects to the sign-in page.
        300..=399 | 401 | 403 => Err(Failure::SessionExpired),
        429 => Err(Failure::RateLimited),
        500..=599 => Err(Failure::ServerError),
        _ => Err(Failure::UnreadableReply),
    }
}

async fn fetch_snapshot(ctx: &FetchContext<'_>, cookie: &str) -> Result<Snapshot, Failure> {
    let header = normalize(cookie)?;
    let mut signer = Signer {
        ctx,
        cookie: &header,
        key: None,
        offset: 0.,
    };
    // Without a key no route can be asked, so its failure is all of theirs.
    signer.key().await?;
    let detail = signer.get("tokenPlan/detail").await;
    let usage = signer.get("tokenPlan/usage").await;
    let balance = signer.get("balance").await;
    let [detail_route, usage_route, balance_route] = [detail, usage, balance];
    let detail_data = detail_route.as_ref().ok().map(Vec::as_slice);
    let usage_data = usage_route.as_ref().ok().map(Vec::as_slice);
    let balance_data = balance_route.as_ref().ok().map(Vec::as_slice);

    for data in [detail_data, usage_data, balance_data]
        .into_iter()
        .flatten()
    {
        if let Some(refusal) = refusal(data) {
            return Err(refusal);
        }
    }

    if detail_data.is_none() && usage_data.is_none() && balance_data.is_none() {
        let all = [&detail_route, &usage_route, &balance_route];
        return Err(worst(all.into_iter().filter_map(|r| r.as_ref().err())));
    }

    let plan = parse_plan(detail_data, usage_data);
    if plan.is_none() && !says_no_plan(detail_data, usage_data) {
        if usage_data.is_none() {
            let pair = [&detail_route, &usage_route];
            return Err(worst(pair.into_iter().filter_map(|r| r.as_ref().err())));
        }
        return Err(plan_failure(usage_data));
    }

    let money = balance_data
        .and_then(|data| parse_balance(data).ok())
        .flatten();
    Ok(Snapshot {
        plan,
        balance: money,
    })
}

fn reading(snapshot: Snapshot, account: AccountKey, now: Instant) -> ProviderUsage {
    let Snapshot { plan, balance } = snapshot;
    let Some(plan) = plan else {
        let Some((amount, currency)) = balance else {
            return ProviderUsage::unavailable(account, Unavailability::XiaomiNoCodingPlan);
        };
        let mut usage = ProviderUsage::new(account, State::Live, Some(now));
        usage.has_balance = true;
        usage.credit_remaining = Some(CreditAmount { amount, currency });
        return usage;
    };
    let mut window = UsageWindow::new(
        "xiaomi.plan",
        Kind::Monthly,
        plan.used as f64 / plan.limit as f64,
        30 * 86_400,
        plan.period_end,
    );
    window.reports_length = false;
    window.is_exhausted = plan.used >= plan.limit;
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = vec![window];
    usage.plan = plan.code;
    usage.has_balance = balance.is_some();
    usage
}

#[async_trait]
impl UsageProvider for XiaomiMiMo {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx
            .credential
            .as_deref()
            .filter(|cookie| !cookie.is_empty())
        else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::XiaomiSessionMissing);
        };
        match fetch_snapshot(&ctx, cookie).await {
            Ok(snapshot) => reading(snapshot, ctx.account.clone(), ctx.env.clock.now()),
            Err(error) => ProviderUsage::unavailable(ctx.account, error.reason()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::{Exchange, ReplayHttp, offline};

    const DETAIL: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/xiaomi-plan-detail.json");
    const USAGE: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/xiaomi-plan-usage.json");
    const BALANCE: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/xiaomi-balance.json");
    const NO_PLAN: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/xiaomi-no-plan.json");
    const SIGNED_OUT: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/xiaomi-signed-out.json");

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::XiaomiMiMo)
    }

    // XiaomiMiMoTests.normalizeKeepsOnlyWhatIsNeeded
    #[test]
    fn normalize_keeps_only_what_is_needed() {
        let header = "_ga=GA1.1.99; mimo-mi-st_serviceToken=abc123; \
            userId=42; sensorsdata=xyz; mimo-mi-st_ph=ph1";
        let kept = normalize(header).unwrap();
        assert!(kept.contains("mimo-mi-st_serviceToken=abc123"));
        assert!(kept.contains("userId=42"));
        assert!(kept.contains("mimo-mi-st_ph=ph1"));
        assert!(!kept.contains("_ga"));
        assert!(!kept.contains("sensorsdata"));
    }

    // XiaomiMiMoTests.normalizeDoesNotNeedUserId
    #[test]
    fn normalize_does_not_need_the_user_id() {
        assert_eq!(
            normalize("mimo-mi-st_serviceToken=t").as_deref(),
            Ok("mimo-mi-st_serviceToken=t")
        );
    }

    // XiaomiMiMoTests.normalizeNeedsTheServiceToken
    #[test]
    fn normalize_needs_the_service_token() {
        for header in ["mimo-mi-st_ph=abc123; _ga=1", "userId=42; _ga=1"] {
            assert_eq!(normalize(header), Err(Failure::InvalidCookie));
        }
    }

    // XiaomiMiMoTests.normalizeAcceptsAPastedHeader
    #[test]
    fn normalize_accepts_a_pasted_header() {
        let kept = normalize("Cookie: mimo-mi-st_serviceToken=t; userId=1").unwrap();
        assert_eq!(kept, "mimo-mi-st_serviceToken=t; userId=1");
    }

    // XiaomiMiMoTests.normalizeRefusesInjection
    #[test]
    fn normalize_refuses_injection() {
        assert_eq!(
            normalize("mimo-mi-st_serviceToken=a\r\nX-Evil: 1; userId=1"),
            Err(Failure::InvalidCookie)
        );
    }

    // XiaomiMiMoTests.normalizeTakesTheFirstOfADuplicate
    #[test]
    fn normalize_takes_the_first_of_a_duplicate() {
        let kept =
            normalize("mimo-mi-st_serviceToken=first; userId=1; mimo-mi-st_serviceToken=second")
                .unwrap();
        assert!(kept.contains("mimo-mi-st_serviceToken=first"));
        assert!(!kept.contains("second"));
    }

    // XiaomiMiMoTests.signingStringStripsTheDeploymentPrefix, signingStringSortsQuery
    #[test]
    fn what_is_signed_is_the_api_s_path_and_a_sorted_query() {
        assert_eq!(
            signing_string(&format!("{BASE}/tokenPlan/detail"), "1766500000"),
            "GET\n/api/v1/tokenPlan/detail\n\n\n1766500000"
        );
        assert_eq!(
            signing_string("https://mimo.mi.com/platform/api/v1/x?b=2&a=1&b=0", "1"),
            "GET\n/api/v1/x\na=1&b=0&b=2\n\n1"
        );
    }

    // XiaomiMiMoTests.signatureMatchesTheConsole
    #[test]
    fn the_signature_matches_the_console() {
        assert_eq!(
            signature("GET\n/api/v1/tokenPlan/detail\n\n\n1766500000", "test-key"),
            "6e5563da7eb19b4eb718c0667b19a34905b06e3f78cdc2db0ae61c5562fedb91"
        );
    }

    // XiaomiMiMoTests.signKeyIsReadFromBothShapes, brokenSignKeyThrows
    #[test]
    fn a_sign_key_is_read_wrapped_or_bare() {
        for body in [
            r#"{"code":200,"data":{"signKey":"k","epoch":1766500000,"expiresAt":1766586400}}"#,
            r#"{"signKey":"k","epoch":"1766500000"}"#,
        ] {
            let key = parse_sign_key(body.as_bytes()).unwrap();
            assert_eq!(key.key, "k");
            assert_eq!(key.epoch, 1_766_500_000);
            assert_eq!(key.expires_at, 1_766_586_400.);
        }
        assert!(parse_sign_key(br#"{"code":500}"#).is_none());
    }

    // XiaomiMiMoTests.signRefusalIsRead
    #[test]
    fn a_refused_signature_is_read_from_the_code_or_the_message() {
        for (body, refusal) in [
            (
                r#"{"code":"SIGN_KEY_MISSING"}"#,
                Some(SignRefusal::KeyMissing),
            ),
            (
                r#"{"code":"TIMESTAMP_INVALID","message":"x"}"#,
                Some(SignRefusal::TimestampInvalid),
            ),
            (
                r#"{"message":"签名校验失败"}"#,
                Some(SignRefusal::SignInvalid),
            ),
            (r#"{"code":401,"loginUrl":"x"}"#, None),
            (
                r#"{"code":401,"message":"签名密钥不存在或已过期"}"#,
                Some(SignRefusal::KeyMissing),
            ),
        ] {
            assert_eq!(sign_refusal(body.as_bytes()), refusal, "{body}");
        }
    }

    fn answer(path: &str, sent: Headers, server_time: i64, body: &str) -> Exchange {
        let mut request = Request::get(format!("{BASE}/{path}"));
        request.headers = sent;
        let headers = Headers::from([("X-Server-Time".into(), server_time.to_string())]);
        let reply = Response {
            status: 200,
            headers,
            body: body.as_bytes().to_vec(),
        };
        (request, Ok(reply))
    }

    fn signed(path: &str, epoch: i64, timestamp: &str) -> Headers {
        let canonical = signing_string(&format!("{BASE}/{path}"), timestamp);
        Headers::from([
            ("Cookie".into(), "mimo-mi-st_serviceToken=tok".into()),
            (
                "X-Sign".into(),
                signature(&canonical, &format!("key-{epoch}")),
            ),
            ("X-Timestamp".into(), timestamp.into()),
            ("X-Key-Epoch".into(), epoch.to_string()),
        ])
    }

    async fn fetched(exchanges: Vec<Exchange>) -> ProviderUsage {
        let now = "2026-09-24T08:00:00Z".parse::<Instant>().unwrap();
        let mut env = offline("/home/user".into(), now);
        let http = std::sync::Arc::new(ReplayHttp::new(exchanges));
        env.http = http.clone();
        let usage = XiaomiMiMo
            .fetch(FetchContext {
                account: account(),
                credential: Some("mimo-mi-st_serviceToken=tok".into()),
                server_address: None,
                site: None,
                source: UsageSource::Automatic,
                settings: &serde_json::Map::new(),
                env: &env,
            })
            .await;
        assert_eq!(http.finish().err(), None);
        usage
    }

    // XiaomiMiMoSigningTests.signedFetch
    #[tokio::test]
    async fn a_refused_key_or_clock_is_read_again_once() {
        // The server's clock is what is signed with, not this computer's.
        let at = 1_766_500_000_000;
        let key = |epoch: i64| {
            let body = format!(
                r#"{{"code":200,"data":{{"signKey":"key-{epoch}","epoch":{epoch},"expiresAt":1766586400}}}}"#
            );
            answer("user/sign-key", Headers::new(), at, &body)
        };
        let (detail, usage) = ("tokenPlan/detail", "tokenPlan/usage");
        let reading = fetched(vec![
            key(1),
            answer(
                detail,
                signed(detail, 1, "1766500000"),
                at,
                r#"{"code":"SIGN_KEY_MISSING"}"#,
            ),
            key(2),
            answer(detail, signed(detail, 2, "1766500000"), at, DETAIL),
            answer(
                usage,
                signed(usage, 2, "1766500000"),
                at + 9_000,
                r#"{"code":"TIMESTAMP_INVALID"}"#,
            ),
            answer(usage, signed(usage, 2, "1766500009"), at, USAGE),
            answer("balance", signed("balance", 2, "1766500000"), at, BALANCE),
        ])
        .await;
        assert_eq!(reading.state, State::Live);
        assert_eq!(reading.windows[0].used_fraction, 0.375);
        assert!(reading.has_balance);
    }

    // XiaomiMiMoSigningTests.signedOutKeyRoute
    #[tokio::test]
    async fn a_session_refused_by_the_key_route_is_an_expired_one() {
        let reading = fetched(vec![answer("user/sign-key", Headers::new(), 0, SIGNED_OUT)]).await;
        assert_eq!(
            reading.state,
            State::Unavailable {
                reason: Unavailability::XiaomiSessionExpired
            }
        );
    }

    // XiaomiMiMoTests.planIsReadFromBothRoutes
    #[test]
    fn plan_is_read_from_both_routes() {
        let plan = parse_plan(Some(DETAIL.as_bytes()), Some(USAGE.as_bytes())).unwrap();
        assert_eq!(plan.used, 3_750_000);
        assert_eq!(plan.limit, 10_000_000);
        assert_eq!(plan.code.as_deref(), Some("coding-pro"));
        assert_eq!(plan.period_end, date("2026-10-01 00:00:00"));
        assert!(plan.period_end.is_some());
    }

    // XiaomiMiMoTests.noPlanIsNil
    #[test]
    fn no_plan_is_nil() {
        assert_eq!(
            parse_plan(Some(DETAIL.as_bytes()), Some(NO_PLAN.as_bytes())),
            None
        );
    }

    // XiaomiMiMoTests.expiredPlanIsNotDrawn
    #[test]
    fn expired_plan_is_not_drawn() {
        let detail = br#"{"code":0,"data":{"planCode":"coding-pro","currentPeriodEnd":"2026-08-01 00:00:00","expired":true}}"#;
        assert_eq!(parse_plan(Some(detail), Some(USAGE.as_bytes())), None);
    }

    // XiaomiMiMoTests.planWorksWithoutDetail
    #[test]
    fn plan_works_without_detail() {
        let plan = parse_plan(None, Some(USAGE.as_bytes())).unwrap();
        assert_eq!(plan.used, 3_750_000);
        assert_eq!(plan.period_end, None);
        assert_eq!(plan.code, None);
    }

    // XiaomiMiMoTests.balanceIsReadWithItsCurrency
    #[test]
    fn balance_is_read_with_its_currency() {
        let money = parse_balance(BALANCE.as_bytes()).unwrap().unwrap();
        assert_eq!(money.0, 42.75);
        assert_eq!(money.1, "CNY");
    }

    // XiaomiMiMoTests.signedOutEnvelopeIsNotAPlan
    #[test]
    fn signed_out_envelope_is_not_a_plan() {
        let data = SIGNED_OUT.as_bytes();
        assert_eq!(parse_plan(Some(data), Some(data)), None);
        assert_eq!(parse_balance(data), Ok(None));
    }

    // XiaomiMiMoTests.nonZeroCodeIsNotAPlan
    #[test]
    fn non_zero_code_is_not_a_plan() {
        let broken = br#"{"code":500,"message":"internal error","data":{"monthUsage":{"percent":0,
            "items":[{"name":"Coding Plan","used":1,"limit":100,"percent":1}]}}}"#;
        assert_eq!(parse_plan(None, Some(broken)), None);
    }

    // XiaomiMiMoTests.nonZeroDetailCodeIsIgnored
    #[test]
    fn non_zero_detail_code_is_ignored() {
        let broken = br#"{"code":401,"data":{"planCode":"leaked","currentPeriodEnd":"2026-10-01 00:00:00","expired":false}}"#;
        let plan = parse_plan(Some(broken), Some(USAGE.as_bytes())).unwrap();
        assert_eq!(plan.code, None);
        assert_eq!(plan.period_end, None);
    }

    // XiaomiMiMoTests.monthlyWindowDoesNotClaimALength
    #[test]
    fn monthly_window_does_not_claim_a_length() {
        let plan = parse_plan(Some(DETAIL.as_bytes()), Some(USAGE.as_bytes())).unwrap();
        let mut window = UsageWindow::new(
            "xiaomi.plan",
            Kind::Monthly,
            plan.used as f64 / plan.limit as f64,
            30 * 86_400,
            plan.period_end,
        );
        window.reports_length = false;
        assert!(!window.reports_length);
        let now = "2026-09-24T08:00:00Z".parse::<Instant>().unwrap();
        assert_eq!(window.elapsed_fraction(now), None);
    }

    // XiaomiMiMoTests.noPlanBalanceIsAReading
    #[test]
    fn no_plan_balance_is_a_reading() {
        let now = "2026-09-24T08:00:00Z".parse::<Instant>().unwrap();
        let snapshot = Snapshot {
            plan: None,
            balance: Some((52.3, "CNY".into())),
        };
        let usage = reading(snapshot, account(), now);
        assert_eq!(usage.state, State::Live);
        assert!(usage.windows.is_empty());
        let credit = usage.credit_remaining.as_ref().unwrap();
        assert_eq!(credit.amount, 52.3);
        assert_eq!(credit.currency, "CNY");
        assert!(usage.has_balance);
    }

    // XiaomiMiMoTests.noPlanNoBalance
    #[test]
    fn no_plan_no_balance() {
        let now = "2026-09-24T08:00:00Z".parse::<Instant>().unwrap();
        let usage = reading(
            Snapshot {
                plan: None,
                balance: None,
            },
            account(),
            now,
        );
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::XiaomiNoCodingPlan
            }
        );
    }

    // XiaomiMiMoTests.planKeepsBalanceAsALine
    #[test]
    fn plan_keeps_balance_as_a_line() {
        let now = "2026-09-24T08:00:00Z".parse::<Instant>().unwrap();
        let snapshot = Snapshot {
            plan: Some(Plan {
                used: 1,
                limit: 10,
                period_end: None,
                code: Some("coding-pro".into()),
            }),
            balance: Some((52.3, "CNY".into())),
        };
        let usage = reading(snapshot, account(), now);
        assert_eq!(usage.windows.len(), 1);
        assert!(usage.credit_remaining.is_none());
        assert!(usage.has_balance);
    }

    // XiaomiMiMoTests.onlyAStatedNoPlan
    #[test]
    fn only_a_stated_no_plan() {
        assert!(says_no_plan(None, Some(NO_PLAN.as_bytes())));
        assert!(!says_no_plan(None, None));
        assert!(!says_no_plan(
            None,
            Some(br#"{"code":500,"data":{"monthUsage":{"items":[]}}}"#)
        ));
        assert!(!says_no_plan(None, Some(b"not json")));
        let expired = br#"{"code":0,"data":{"planCode":"coding-pro","currentPeriodEnd":"2026-08-01 00:00:00","expired":true}}"#;
        assert!(says_no_plan(Some(expired), Some(USAGE.as_bytes())));
    }
}

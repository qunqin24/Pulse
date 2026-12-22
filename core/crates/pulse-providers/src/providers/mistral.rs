use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use pulse_platform::{Request, Response};
use serde::Deserialize;
use serde_json::Value;

pub struct Mistral;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Mistral,
    display_name: "Mistral",
    billing: Billing::Subscription,
    icon_resource: "mistral",
    credential: Credential::SessionCookie {
        host: "mistral.ai",
        cookies: &["ory_session_*", "csrftoken"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "mistral",
    discovery_paths: &[".vibe"],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const CREDITS_ENDPOINT: &str = "https://admin.mistral.ai/api/billing/credits";
const SUBSCRIPTION_PAGE: &str = "https://admin.mistral.ai/subscription";
const VIBE_ENDPOINT: &str = "https://console.mistral.ai/api-ui/trpc/billing.vibeUsage?batch=1&input=%7B%220%22%3A%7B%22json%22%3Anull%2C%22meta%22%3A%7B%22values%22%3A%5B%22undefined%22%5D%2C%22v%22%3A1%7D%7D%7D";

#[derive(Clone, PartialEq, Eq)]
struct Cookies {
    session: Vec<String>,
    csrf: Option<String>,
}

impl Cookies {
    fn header(&self) -> String {
        let mut parts = self.session.clone();
        if let Some(csrf) = &self.csrf {
            parts.push(format!("csrftoken={csrf}"));
        }
        parts.join("; ")
    }
}

fn trim_swift_whitespace(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() && c != '\n' && c != '\r')
}

/// Only the Ory session and the CSRF token out of a pasted `Cookie:` header.
fn session_cookies(header: &str) -> Option<Cookies> {
    let mut text = header.trim_matches(char::is_whitespace);
    if text
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("cookie:"))
    {
        text = text.get(7..).unwrap_or("");
    }
    let mut session = Vec::new();
    let mut csrf = None;
    for part in text.split(';') {
        if part.is_empty() {
            continue;
        }
        let pair = trim_swift_whitespace(part);
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        if value.is_empty() || value.contains([',', '\r', '\n']) {
            continue;
        }
        if name.starts_with("ory_session_") && name.chars().count() > "ory_session_".chars().count()
        {
            session.push(format!("{name}={value}"));
        } else if name == "csrftoken" && csrf.is_none() {
            csrf = Some(value.to_owned());
        }
    }
    (!session.is_empty()).then_some(Cookies { session, csrf })
}

fn admin_request(url: &str, cookies: &Cookies, accept: &str) -> Request {
    let mut request = Request::get(url);
    request.headers.insert("Cookie".into(), cookies.header());
    request.headers.insert("Accept".into(), accept.into());
    request
        .headers
        .insert("Origin".into(), "https://admin.mistral.ai".into());
    request.headers.insert(
        "Referer".into(),
        "https://admin.mistral.ai/organization/billing".into(),
    );
    if let Some(csrf) = &cookies.csrf {
        request.headers.insert("X-CSRFTOKEN".into(), csrf.clone());
    }
    request
}

fn vibe_request(cookies: &Cookies) -> Request {
    let mut request = Request::get(VIBE_ENDPOINT);
    request.headers.insert("Cookie".into(), cookies.header());
    request.headers.insert("Accept".into(), "*/*".into());
    if let Some(csrf) = &cookies.csrf {
        request.headers.insert("X-CSRFToken".into(), csrf.clone());
    }
    request
}

fn profile_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|text| !text.is_empty())?;
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

/// A redirect is a session that no longer works; everything else means what it
/// means everywhere.
fn status(reply: Response) -> Result<Vec<u8>, Unavailability> {
    if (300..400).contains(&reply.status) {
        return Err(Unavailability::SessionExpired);
    }
    profile_http::classify(reply, Unavailability::SessionExpired)
}

async fn fetch_data(ctx: &FetchContext<'_>, request: Request) -> Result<Vec<u8>, Unavailability> {
    match ctx.env.http.send(request).await {
        Ok(reply) => status(reply),
        Err(_) => Err(Unavailability::Unreachable),
    }
}

#[derive(Deserialize)]
struct CreditReply {
    #[serde(rename = "wallet_amount")]
    wallet_amount: Option<f64>,
    #[serde(rename = "credit_notes_amount")]
    credit_notes_amount: Option<f64>,
    #[serde(rename = "ongoing_usage_balance")]
    ongoing_usage_balance: Option<f64>,
    currency: Option<String>,
}

fn credit_from(data: &[u8]) -> Option<CreditAmount> {
    let reply: CreditReply = serde_json::from_slice(data).ok()?;
    let wallet = reply.wallet_amount?;
    let currency = reply
        .currency?
        .trim_matches(|c: char| c.is_whitespace() && c != '\n' && c != '\r')
        .to_uppercase();
    if currency.chars().count() != 3 {
        return None;
    }
    let available = wallet + reply.credit_notes_amount.unwrap_or(0.0)
        - reply.ongoing_usage_balance.unwrap_or(0.0);
    if !available.is_finite() || available < 0.0 {
        return None;
    }
    Some(CreditAmount {
        amount: available,
        currency,
    })
}

#[derive(Clone, Debug, PartialEq)]
struct Allowance {
    percent_used: f64,
    resets_at: Option<Instant>,
}

#[derive(Default)]
struct Allowances {
    api: Option<Allowance>,
    vibe: Option<Allowance>,
}

fn container_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut closers: Vec<u8> = Vec::new();
    let mut in_string = false;
    let mut escaped = false;
    let mut index = start;
    while index < bytes.len() {
        let character = *bytes.get(index)?;
        if in_string {
            if escaped {
                escaped = false;
            } else if character == b'\\' {
                escaped = true;
            } else if character == b'"' {
                in_string = false;
            }
        } else {
            match character {
                b'"' => in_string = true,
                b'[' => closers.push(b']'),
                b'{' => closers.push(b'}'),
                b']' | b'}' => {
                    if closers.last() != Some(&character) {
                        return None;
                    }
                    closers.pop();
                    if closers.is_empty() {
                        return Some(index + 1);
                    }
                }
                _ => {}
            }
        }
        index += 1;
    }
    None
}

fn number_int_value(value: &Value) -> Option<i64> {
    match value {
        Value::Bool(flag) => Some(if *flag { 1 } else { 0 }),
        Value::Number(number) => {
            if let Some(value) = number.as_i64() {
                Some(value)
            } else if let Some(value) = number.as_u64() {
                i64::try_from(value).ok()
            } else {
                let value = number.as_f64()?;
                if !value.is_finite() || value < i64::MIN as f64 || value > i64::MAX as f64 {
                    None
                } else {
                    Some(value.trunc() as i64)
                }
            }
        }
        _ => None,
    }
}

fn flight_stream(html: &str) -> String {
    let marker = "self.__next_f.push(";
    let mut chunks: Vec<String> = Vec::new();
    let mut cursor = 0usize;
    while let Some(rest) = html.get(cursor..) {
        let Some(found) = rest.find(marker) else {
            break;
        };
        cursor += found + marker.len();
        let tail = html.get(cursor..).unwrap_or("");
        let Some((offset, character)) = tail
            .char_indices()
            .find(|(_, character)| !character.is_whitespace())
        else {
            continue;
        };
        if character != '[' {
            continue;
        }
        let start = cursor + offset;
        let Some(end) = container_end(html, start) else {
            continue;
        };
        if let Some(slice) = html.get(start..end) {
            if let Ok(Value::Array(array)) = serde_json::from_str::<Value>(slice) {
                if array.len() >= 2 && array.first().and_then(number_int_value) == Some(1) {
                    if let Some(Value::String(chunk)) = array.get(1) {
                        chunks.push(chunk.clone());
                    }
                }
            }
        }
        cursor = end;
    }
    chunks.join("")
}

#[derive(Deserialize)]
struct BudgetReply {
    #[serde(rename = "usage_percentage")]
    usage_percentage: Option<f64>,
    #[serde(rename = "reset_at")]
    reset_at: Option<String>,
}

fn allowance_reply(reply: &BudgetReply) -> Option<Allowance> {
    let percent = reply
        .usage_percentage
        .filter(|percent| percent.is_finite() && *percent >= 0.0)?;
    let stamp = reply
        .reset_at
        .as_deref()
        .map(|stamp| stamp.strip_prefix("$D").unwrap_or(stamp));
    Some(Allowance {
        percent_used: percent,
        resets_at: profile_date(stamp),
    })
}

fn allowance_from_budget(data: &[u8]) -> Option<Allowance> {
    let reply: BudgetReply = serde_json::from_slice(data).ok()?;
    allowance_reply(&reply)
}

fn budget(named: &str, stream: &str) -> Option<Allowance> {
    let mut found = std::collections::BTreeSet::new();
    let mut budgets: Vec<Allowance> = Vec::new();
    let mut cursor = 0usize;
    let needle = format!("\"{named}\":");
    while let Some(rest) = stream.get(cursor..) {
        let Some(found_at) = rest.find(&needle) else {
            break;
        };
        cursor += found_at + needle.len();
        let tail = stream.get(cursor..).unwrap_or("");
        let Some((offset, character)) = tail
            .char_indices()
            .find(|(_, character)| !character.is_whitespace())
        else {
            break;
        };
        if character != '{' {
            continue;
        }
        let start = cursor + offset;
        let Some(end) = container_end(stream, start) else {
            continue;
        };
        let Some(object) = stream.get(start..end) else {
            continue;
        };
        cursor = end;
        if !found.insert(object.to_owned()) {
            continue;
        }
        if let Some(budget) = allowance_from_budget(object.as_bytes()) {
            budgets.push(budget);
        }
    }
    if budgets.len() == 1 {
        budgets.pop()
    } else {
        None
    }
}

fn allowances_from_page(html: &str) -> Allowances {
    let stream = flight_stream(html);
    Allowances {
        api: budget("api_budget", &stream),
        vibe: budget("vibe_budget", &stream),
    }
}

#[derive(Deserialize)]
struct VibeReply {
    result: Option<VibeResult>,
}

#[derive(Deserialize)]
struct VibeResult {
    data: Option<VibePayload>,
}

#[derive(Deserialize)]
struct VibePayload {
    json: Option<BudgetReply>,
}

fn vibe_from(data: &[u8]) -> Option<Allowance> {
    let replies: Vec<VibeReply> = serde_json::from_slice(data).ok()?;
    let json = replies
        .first()?
        .result
        .as_ref()?
        .data
        .as_ref()?
        .json
        .as_ref()?;
    allowance_reply(json)
}

fn reading(
    allowances: Allowances,
    credit: Option<CreditAmount>,
    account: AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    let mut windows = Vec::new();
    for (id, scope, allowance) in [
        ("api", "API", allowances.api.as_ref()),
        ("vibe", "Vibe", allowances.vibe.as_ref()),
    ] {
        if let Some(allowance) = allowance {
            let mut window = UsageWindow::new(
                format!("mistral.{id}"),
                Kind::Monthly,
                allowance.percent_used / 100.0,
                30 * 86_400,
                allowance.resets_at,
            );
            window.scope = Some(scope.to_owned());
            window.reports_length = false;
            window.is_exhausted = allowance.percent_used >= 100.0;
            windows.push(window);
        }
    }
    if windows.is_empty() && credit.is_none() {
        return Err(Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.has_balance = credit.is_some();
    usage.credit_remaining = credit;
    Ok(usage)
}

#[async_trait]
impl UsageProvider for Mistral {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(pasted) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let Some(cookies) = session_cookies(pasted) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let credit = match fetch_data(
            &ctx,
            admin_request(CREDITS_ENDPOINT, &cookies, "application/json"),
        )
        .await
        {
            Ok(body) => credit_from(&body),
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let mut allowances = Allowances::default();
        if let Ok(page) = fetch_data(
            &ctx,
            admin_request(SUBSCRIPTION_PAGE, &cookies, "text/html"),
        )
        .await
        {
            allowances = allowances_from_page(&String::from_utf8_lossy(&page));
        }
        if allowances.vibe.is_none() && cookies.csrf.is_some() {
            if let Ok(body) = fetch_data(&ctx, vibe_request(&cookies)).await {
                allowances.vibe = vibe_from(&body);
            }
        }
        let result = reading(allowances, credit, ctx.account.clone(), ctx.env.clock.now());
        result.unwrap_or_else(|reason| ProviderUsage::unavailable(ctx.account, reason))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREDITS: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/mistral-credits.json");
    const VIBE: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/mistral-vibe-usage.json");

    fn fixed_now() -> Instant {
        DateTime::parse_from_rfc3339("2026-12-20T08:00:00.000Z")
            .map(|date| date.with_timezone(&Utc))
            .unwrap_or_default()
    }

    fn page(stream: &str, pieces: usize) -> String {
        let characters: Vec<char> = stream.chars().collect();
        let size = (characters.len() / pieces).max(1);
        let mut scripts = Vec::new();
        for chunk in characters.chunks(size) {
            let piece: String = chunk.iter().collect();
            let pushed = serde_json::to_string(&serde_json::json!([1, piece]))
                .unwrap_or_else(|_| "[]".into());
            scripts.push(format!("<script>self.__next_f.push({pushed})</script>"));
        }
        format!(
            "<html><body><script>self.__next_f.push([0])</script>{}</body></html>",
            scripts.join("")
        )
    }

    fn budgets() -> &'static str {
        r#"5:["$","div",null,{"budget":{"api_budget":{"usage_percentage":42.5,"initial_budget":10,"currency":"EUR","reset_at":"$D2026-10-01T00:00:00.000Z"},"vibe_budget":{"usage_percentage":12,"initial_budget":20,"currency":"EUR","reset_at":"2026-10-01T00:00:00Z"}}}]

"#
    }

    fn budget_allowance(percent: f64, reset: Option<&str>) -> Allowance {
        Allowance {
            percent_used: percent,
            resets_at: profile_date(reset),
        }
    }

    // MistralTests.allowances
    #[test]
    fn allowances_read_from_page() {
        let found = allowances_from_page(&page(budgets(), 3));
        assert_eq!(
            found.api,
            Some(budget_allowance(42.5, Some("2026-10-01T00:00:00Z")))
        );
        assert_eq!(
            found.vibe,
            Some(budget_allowance(12.0, Some("2026-10-01T00:00:00Z")))
        );
    }

    // MistralTests.noAllowance
    #[test]
    fn page_without_or_conflicting_allowance() {
        let empty = allowances_from_page(&page(r#"1:["$","p",null,{"children":"Free"}]"#, 2));
        assert_eq!(empty.api, None);
        assert_eq!(empty.vibe, None);
        let signed_out = allowances_from_page("<html>signed out</html>");
        assert_eq!(signed_out.api, None);
        assert_eq!(signed_out.vibe, None);

        let twice = "1:{\"api_budget\":{\"usage_percentage\":10}}\n2:{\"api_budget\":{\"usage_percentage\":90}}";
        assert_eq!(allowances_from_page(&page(twice, 2)).api, None);
        let same = "1:{\"api_budget\":{\"usage_percentage\":10}}\n2:{\"api_budget\":{\"usage_percentage\":10}}";
        assert_eq!(
            allowances_from_page(&page(same, 2))
                .api
                .map(|a| a.percent_used),
            Some(10.0)
        );
        let negative =
            allowances_from_page(&page(r#"1:{"vibe_budget":{"usage_percentage":-4}}"#, 2));
        assert_eq!(negative.vibe, None);
    }

    // MistralTests.vibe
    #[test]
    fn vibe_from_console() {
        assert_eq!(
            vibe_from(VIBE.as_bytes()),
            Some(budget_allowance(37.0, Some("2026-07-01T00:00:00Z")))
        );
        assert_eq!(vibe_from(b"[]"), None);
        assert_eq!(vibe_from(b"<html>"), None);
    }

    // MistralTests.credit
    #[test]
    fn available_credit() {
        assert!(
            credit_from(CREDITS.as_bytes())
                == Some(CreditAmount {
                    amount: 13.25,
                    currency: "USD".into(),
                })
        );
        assert!(
            credit_from(br#"{"wallet_amount":1,"ongoing_usage_balance":3,"currency":"EUR"}"#)
                .is_none()
        );
        assert!(credit_from(br#"{"wallet_amount":5}"#).is_none());
        assert!(credit_from(b"<html>").is_none());
    }

    // MistralTests.reading
    #[test]
    fn reading_windows_and_balance() {
        let allowances = allowances_from_page(&page(budgets(), 2));
        let credit = credit_from(CREDITS.as_bytes());
        let usage = reading(
            allowances,
            credit,
            AccountKey::primary(ProviderId::Mistral),
            fixed_now(),
        )
        .unwrap_or_else(|reason| {
            ProviderUsage::unavailable(AccountKey::primary(ProviderId::Mistral), reason)
        });
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == AccountKey::primary(ProviderId::Mistral));
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|window| window.scope.as_deref())
                .collect::<Vec<_>>(),
            [Some("API"), Some("Vibe")]
        );
        let fractions: Vec<f64> = usage.windows.iter().map(|w| w.used_fraction).collect();
        assert!((fractions[0] - 0.425).abs() < 1e-12);
        assert!((fractions[1] - 0.12).abs() < 1e-12);
        assert!(
            usage
                .windows
                .iter()
                .all(|w| w.kind == Kind::Monthly && !w.reports_length)
        );
        assert!(
            usage.credit_remaining
                == Some(CreditAmount {
                    amount: 13.25,
                    currency: "USD".into(),
                })
        );
        assert!(usage.has_balance);
    }

    // MistralTests.nothing
    #[test]
    fn nothing_reported() {
        let account = AccountKey::primary(ProviderId::Mistral);
        assert_eq!(
            reading(Allowances::default(), None, account, fixed_now()).err(),
            Some(Unavailability::NoLimitsReported)
        );
    }

    // MistralTests.cookies
    #[test]
    fn cookies_kept_from_header() {
        let cookies = session_cookies(
            "Cookie: _ga=GA1; ory_session_coolstack=abc; csrftoken=tok; ajs_user_id=me; ory_session_=empty",
        )
        .expect("cookies");
        assert_eq!(cookies.session, ["ory_session_coolstack=abc"]);
        assert_eq!(cookies.csrf.as_deref(), Some("tok"));
        assert_eq!(cookies.header(), "ory_session_coolstack=abc; csrftoken=tok");
        assert!(session_cookies("csrftoken=tok; _ga=GA1").is_none());
        assert!(session_cookies("ory_session_x=").is_none());
    }

    // MistralTests.statuses
    #[test]
    fn status_mapping() {
        let response = |status: u16| Response {
            status,
            headers: Default::default(),
            body: Vec::new(),
        };
        for (code, reason) in [
            (302, Unavailability::SessionExpired),
            (303, Unavailability::SessionExpired),
            (401, Unavailability::SessionExpired),
            (403, Unavailability::SessionExpired),
            (429, Unavailability::RateLimited),
            (500, Unavailability::ServerError),
        ] {
            assert_eq!(status(response(code)), Err(reason));
        }
    }
}

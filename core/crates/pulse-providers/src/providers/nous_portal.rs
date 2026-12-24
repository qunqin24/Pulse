use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use pulse_model::{
    CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Paths;
use serde_json::{Map, Value};

pub struct NousPortal;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::NousPortal,
    display_name: "Nous Portal",
    billing: Billing::Subscription,
    icon_resource: "hermesagent",
    credential: Credential::LocalLogin,
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "nous-portal",
    discovery_paths: &[".hermes"],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};
const DEFAULT_PORTAL: &str = "https://portal.nousresearch.com";
const EXPIRY_SKEW_SECONDS: i64 = 60;

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|text| !text.is_empty())?;
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn trim_whitespaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c == '\t'
            || matches!(
                c,
                ' ' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
                    ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
            )
    })
}

fn trusted_portal(raw: Option<&str>) -> Option<String> {
    let mut text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    while let Some(stripped) = text.strip_suffix('/') {
        text = stripped;
    }
    let (scheme, rest) = text.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") || rest.contains('\\') {
        return None;
    }
    let authority = rest.split('/').next().unwrap_or("");
    if authority.contains('@') || authority.contains(':') {
        return None;
    }
    let parsed = url::Url::parse(text).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let trusted = host == "nousresearch.com" || host.ends_with(".nousresearch.com");
    if parsed.scheme() != "https"
        || !trusted
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
        || !(parsed.path().is_empty() || parsed.path() == "/")
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return None;
    }
    Some(text.to_owned())
}

fn jwt_expiry(token: &str) -> Option<Instant> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let payload = parts.get(1)?.replace('-', "+").replace('_', "/");
    let mut padded = payload;
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    let bytes = STANDARD.decode(padded).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let claims = value.as_object()?;
    let exp = match claims.get("exp")? {
        Value::Number(number) => number.as_f64()?,
        _ => return None,
    };
    if !exp.is_finite() {
        return None;
    }
    let millis = (exp * 1000.0).round();
    if !millis.is_finite() || millis < i64::MIN as f64 || millis > i64::MAX as f64 {
        return None;
    }
    DateTime::from_timestamp_millis(millis as i64)
}

#[derive(Clone)]
struct StoredLogin {
    token: String,
    portal: String,
    expires_at: Option<Instant>,
}

fn entry(state: &Map<String, Value>) -> Option<StoredLogin> {
    let token = state
        .get("access_token")?
        .as_str()?
        .trim_matches(char::is_whitespace);
    if token.is_empty() {
        return None;
    }
    let portal = trusted_portal(state.get("portal_base_url").and_then(Value::as_str))
        .unwrap_or_else(|| DEFAULT_PORTAL.to_owned());
    let expires_at =
        parse_date(state.get("expires_at").and_then(Value::as_str)).or_else(|| jwt_expiry(token));
    Some(StoredLogin {
        token: token.to_owned(),
        portal,
        expires_at,
    })
}

fn login_from(data: &[u8]) -> Option<StoredLogin> {
    let value: Value = serde_json::from_slice(data).ok()?;
    let root = value.as_object()?;
    if let Some(providers) = root.get("providers").and_then(Value::as_object) {
        if let Some(nous) = providers.get("nous").and_then(Value::as_object) {
            if let Some(login) = entry(nous) {
                return Some(login);
            }
        }
    }
    if let Some(pool) = root.get("credential_pool").and_then(Value::as_object) {
        if let Some(entries) = pool.get("nous").and_then(Value::as_array) {
            if entries.iter().all(Value::is_object) {
                let mut newest: Option<StoredLogin> = None;
                for item in entries {
                    let Some(object) = item.as_object() else {
                        continue;
                    };
                    let Some(login) = entry(object) else {
                        continue;
                    };
                    let replace = match &newest {
                        None => true,
                        Some(current) => {
                            let left = current.expires_at.unwrap_or(DateTime::<Utc>::MIN_UTC);
                            let right = login.expires_at.unwrap_or(DateTime::<Utc>::MIN_UTC);
                            left < right
                        }
                    };
                    if replace {
                        newest = Some(login);
                    }
                }
                if let Some(login) = newest {
                    return Some(login);
                }
            }
        }
    }
    entry(root)
}

fn login_files(paths: &dyn Paths) -> Vec<std::path::PathBuf> {
    // A native Windows install keeps `hermes` under `%LOCALAPPDATA%`; older
    // ones, and every other system, `~/.hermes`.
    paths
        .local_data()
        .map(|local| local.join("hermes"))
        .into_iter()
        .chain([paths.home().join(".hermes")])
        .flat_map(|root| {
            [
                root.join("auth.json"),
                root.join("shared").join("nous_auth.json"),
            ]
        })
        .collect()
}

fn stored_login(ctx: &FetchContext<'_>, now: Instant) -> Result<StoredLogin, Unavailability> {
    let mut saw_expired = false;
    for file in login_files(ctx.env.paths.as_ref()) {
        let Some(data) = ctx.env.files.read(&file) else {
            continue;
        };
        let Some(login) = login_from(&data) else {
            continue;
        };
        if let Some(expires_at) = login.expires_at {
            if expires_at - now <= chrono::TimeDelta::seconds(EXPIRY_SKEW_SECONDS) {
                saw_expired = true;
                continue;
            }
        }
        return Ok(login);
    }
    Err(if saw_expired {
        Unavailability::LocalLoginExpired
    } else {
        Unavailability::LocalLoginMissing
    })
}

enum Amount {
    Missing,
    Value(f64),
    Malformed,
}

fn decimal_text(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        index += 1;
    }
    let rest = match bytes.get(index..) {
        Some(rest) => rest,
        None => return false,
    };
    if rest.is_empty() {
        return false;
    }
    let (whole, fraction) = match rest.iter().position(|byte| *byte == b'.') {
        Some(dot) => (
            rest.get(..dot).unwrap_or(&[]),
            Some(rest.get(dot + 1..).unwrap_or(&[])),
        ),
        None => (rest, None),
    };
    if let Some(fraction) = fraction {
        if !fraction.iter().all(u8::is_ascii_digit) {
            return false;
        }
        if whole.is_empty() {
            return !fraction.is_empty();
        }
        return whole.iter().all(u8::is_ascii_digit);
    }
    !whole.is_empty() && whole.iter().all(u8::is_ascii_digit)
}

fn amount(value: Option<&Value>) -> Amount {
    match value {
        None | Some(Value::Null) => Amount::Missing,
        Some(Value::Bool(_)) => Amount::Malformed,
        Some(Value::Number(number)) => match number.as_f64() {
            Some(number) if number.is_finite() => Amount::Value(number),
            _ => Amount::Malformed,
        },
        Some(Value::String(text)) => {
            let trimmed = trim_whitespaces(text);
            if !decimal_text(trimmed) {
                return Amount::Malformed;
            }
            let mut parseable = trimmed.to_owned();
            if parseable.ends_with('.') {
                parseable.push('0');
            }
            match parseable.parse::<f64>() {
                Ok(number) if number.is_finite() => Amount::Value(number),
                _ => Amount::Malformed,
            }
        }
        _ => Amount::Malformed,
    }
}

fn reading(data: &[u8], ctx: &FetchContext<'_>, now: Instant) -> ProviderUsage {
    use Unavailability::*;
    let Ok(value) = serde_json::from_slice::<Value>(data) else {
        return ProviderUsage::unavailable(ctx.account.clone(), UnreadableReply);
    };
    let Some(root) = value.as_object() else {
        return ProviderUsage::unavailable(ctx.account.clone(), UnreadableReply);
    };
    if let Some(error) = root.get("error") {
        if !error.is_null() {
            return ProviderUsage::unavailable(ctx.account.clone(), ServerError);
        }
    }
    let empty = Map::new();
    let subscription = root
        .get("subscription")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let access = root
        .get("paid_service_access")
        .and_then(Value::as_object)
        .unwrap_or(&empty);

    let mut malformed = false;
    let read = |value: Option<&Value>, malformed: &mut bool| match amount(value) {
        Amount::Missing => None,
        Amount::Value(number) => Some(number),
        Amount::Malformed => {
            *malformed = true;
            None
        }
    };
    let monthly = read(subscription.get("monthly_credits"), &mut malformed);
    let remaining = match read(subscription.get("credits_remaining"), &mut malformed) {
        Some(value) => Some(value),
        None => read(access.get("subscription_credits_remaining"), &mut malformed),
    };
    let purchased = match read(root.get("purchased_credits_remaining"), &mut malformed) {
        Some(value) => Some(value),
        None => read(access.get("purchased_credits_remaining"), &mut malformed),
    };
    let total = read(access.get("total_usable_credits"), &mut malformed);
    let rollover = read(subscription.get("rollover_credits"), &mut malformed);

    if malformed
        || [monthly, remaining, purchased, total, rollover]
            .iter()
            .all(Option::is_none)
    {
        return ProviderUsage::unavailable(ctx.account.clone(), UnreadableReply);
    }

    let mut windows = vec![];
    if let (Some(monthly), Some(remaining)) = (monthly, remaining) {
        if monthly > 0.0 {
            let used = (monthly - remaining.max(0.0)).max(0.0);
            let mut window = UsageWindow::new(
                "nousportal.monthly",
                Kind::Monthly,
                used / monthly,
                30 * 86_400,
                parse_date(
                    subscription
                        .get("current_period_end")
                        .and_then(Value::as_str),
                ),
            );
            window.reports_length = false;
            window.is_exhausted = remaining <= 0.0;
            windows.push(window);
        }
    }

    let balance = total.or(purchased);
    if windows.is_empty() && balance.is_none() {
        return ProviderUsage::unavailable(ctx.account.clone(), NoLimitsReported);
    }
    let plan = subscription
        .get("plan")
        .and_then(Value::as_str)
        .map(trim_whitespaces)
        .filter(|plan| !plan.is_empty())
        .map(str::to_owned);
    let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    usage.has_balance = balance.is_some();
    usage.credit_remaining = balance.map(|amount| CreditAmount {
        amount,
        currency: "USD".into(),
    });
    usage
}

#[async_trait]
impl UsageProvider for NousPortal {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let now = ctx.env.clock.now();
        let login = match stored_login(&ctx, now) {
            Ok(login) => login,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let url = format!("{}/api/oauth/account", login.portal);
        let reply = match ctx
            .env
            .http
            .send(profile_http::bearer(url, &login.token))
            .await
        {
            Ok(reply) => reply,
            Err(_) => return ProviderUsage::unavailable(ctx.account, Unavailability::Unreachable),
        };
        let body = match profile_http::classify(reply, Unavailability::LocalLoginExpired) {
            Ok(body) => body,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        reading(&body, &ctx, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // NousPortalTests.jwt
    #[test]
    fn jwt_expiry_claim() {
        let token = "e30.eyJleHAiOjE3ODQxOTYwMDB9.sig";
        assert_eq!(
            jwt_expiry(token),
            DateTime::from_timestamp(1_784_196_000, 0)
        );
        assert_eq!(jwt_expiry("opaque"), None);
    }

    // NousPortalTests.login
    #[test]
    fn trusted_portals() {
        assert_eq!(trusted_portal(Some("https://evil.example.com")), None);
        assert_eq!(trusted_portal(Some("https://notnousresearch.com")), None);
        assert_eq!(trusted_portal(Some("http://portal.nousresearch.com")), None);
        assert_eq!(
            trusted_portal(Some("https://portal.nousresearch.com/steal")),
            None
        );
        assert_eq!(
            trusted_portal(Some("https://preview.nousresearch.com/")).as_deref(),
            Some("https://preview.nousresearch.com")
        );
    }
}

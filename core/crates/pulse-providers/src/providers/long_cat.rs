use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};
use pulse_model::{
    AccountKey, Expiry, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use pulse_platform::{Clock, Request};
use serde_json::{Map, Value};

pub struct LongCat;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::LongCat,
    display_name: "LongCat",
    billing: Billing::Subscription,
    icon_resource: "longcat",
    credential: Credential::SessionCookie {
        host: "longcat.chat",
        cookies: &["passport_token", "uid"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "longcat",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ORIGIN: &str = "https://longcat.chat";
const USER_PATH: &str = "/api/v1/user-current";
const PACKS_PATH: &str = "/api/pay/quota/metering/token-packs/summary";
const USAGE_PATH: &str = "/api/lc-platform/v1/tokenUsage";
const FUEL_PATH: &str = "/api/lc-platform/v1/pending-fuel-packages";

fn number(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    match value {
        Value::Number(number) => number.as_f64().filter(|number| number.is_finite()),
        Value::String(text) => text.parse::<f64>().ok().filter(|number| number.is_finite()),
        _ => None,
    }
}

fn payload(data: &[u8]) -> Result<Map<String, Value>, Unavailability> {
    let mut root = match serde_json::from_slice::<Value>(data) {
        Ok(Value::Object(root)) => root,
        _ => return Err(Unavailability::UnreadableReply),
    };
    if let Some(raw) = root.get("code") {
        let Some(code) = number(Some(raw)).and_then(|value| {
            if !value.is_finite() || value.fract() != 0.0 {
                return None;
            }
            if value < i64::MIN as f64 || value >= 9_223_372_036_854_775_808.0 {
                return None;
            }
            Some(value as i64)
        }) else {
            return Err(Unavailability::UnreadableReply);
        };
        match code {
            0 | 200 => {}
            401 | 403 => return Err(Unavailability::SessionExpired),
            _ => return Err(Unavailability::ServerError),
        }
    }
    if root.contains_key("data") {
        match root.remove("data") {
            Some(Value::Object(payload)) => Ok(payload),
            _ => Err(Unavailability::UnreadableReply),
        }
    } else {
        Ok(root)
    }
}

fn request(path: &str, method: &str, cookie: &str) -> Request {
    let mut request = Request::get(format!("{ORIGIN}{path}"));
    if method == "POST" {
        request.method = "POST".into();
        request.body = Some(b"{}".to_vec());
        request
            .headers
            .insert("Content-Type".into(), "application/json".into());
    }
    request.headers.insert("Cookie".into(), cookie.into());
    request
        .headers
        .insert("Accept".into(), "application/json, text/plain, */*".into());
    request.headers.insert("Origin".into(), ORIGIN.into());
    request
        .headers
        .insert("Referer".into(), format!("{ORIGIN}/platform/usage"));
    request
}

async fn ask(
    ctx: &FetchContext<'_>,
    path: &str,
    method: &str,
    cookie: &str,
) -> Result<Map<String, Value>, Unavailability> {
    let reply = match ctx.env.http.send(request(path, method, cookie)).await {
        Ok(reply) => reply,
        Err(_) => return Err(Unavailability::Unreachable),
    };
    if (300..400).contains(&reply.status) {
        return Err(Unavailability::SessionExpired);
    }
    let body = profile_http::classify(reply, Unavailability::SessionExpired)?;
    payload(&body)
}

fn active_lot(packs: Option<&Map<String, Value>>) -> Option<&Map<String, Value>> {
    let lot = packs?.get("currentLot")?.as_object()?;
    let status = lot.get("status")?.as_str()?.to_uppercase();
    if status != "ACTIVE" {
        return None;
    }
    let total = number(lot.get("totalToken"))?;
    (total > 0.0).then_some(lot)
}

fn allowance(used: f64, total: f64) -> UsageWindow {
    let mut window = UsageWindow::new(
        "longcat.tokens",
        Kind::Credits,
        used / total,
        30 * 86_400,
        None,
    );
    window.reports_length = false;
    window.is_exhausted = used >= total;
    window
}

fn date_from_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let millis = (seconds * 1000.0).round();
    if !millis.is_finite() || millis < i64::MIN as f64 || millis > i64::MAX as f64 {
        return None;
    }
    Instant::from_timestamp_millis(millis as i64)
}

fn profile_date(text: &str) -> Option<Instant> {
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn date(value: Option<&Value>, clock: &dyn Clock) -> Option<Instant> {
    if let Some(epoch) = number(value) {
        let seconds = if epoch > 1_000_000_000_000.0 {
            epoch / 1_000.0
        } else {
            epoch
        };
        return if seconds > 1_000_000_000.0 {
            date_from_seconds(seconds)
        } else {
            None
        };
    }
    let text = value?.as_str()?;
    if let Some(date) = profile_date(text) {
        return Some(date);
    }
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
        .ok()
        .and_then(|naive| clock.local_instant(naive))
}

fn fuel_window(fuel: &Map<String, Value>, now: Instant, clock: &dyn Clock) -> Option<UsageWindow> {
    let total = number(fuel.get("totalQuota")).filter(|total| *total > 0.0)?;
    let packs: Vec<&Map<String, Value>> = fuel
        .get("list")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_object).collect())
        .unwrap_or_default();
    let left: Vec<f64> = packs
        .iter()
        .filter_map(|pack| number(pack.get("availableToken")))
        .filter(|amount| *amount >= 0.0)
        .collect();
    if left.is_empty() {
        return None;
    }
    let remaining: f64 = left.iter().sum();
    let used = (total - remaining).max(0.0);
    let mut window = UsageWindow::new("longcat.fuel", Kind::TopUp, used / total, 60 * 86_400, None);
    window.reports_length = false;
    window.is_exhausted = remaining <= 0.0;
    let parts: Vec<(f64, Instant)> = packs
        .iter()
        .filter_map(|pack| {
            let amount = number(pack.get("availableToken"))?;
            let at = date(pack.get("expireTime"), clock)?;
            Some((amount, at))
        })
        .collect();
    window.next_expiry = Expiry::soonest(&parts, now, |at| clock.local_day(at));
    Some(window)
}

fn reading(
    packs: Option<&Map<String, Value>>,
    token_usage: Option<&Map<String, Value>>,
    fuel: Option<&Map<String, Value>>,
    account: AccountKey,
    now: Instant,
    clock: &dyn Clock,
) -> Result<ProviderUsage, Unavailability> {
    let mut windows = Vec::new();
    if let Some(lot) = active_lot(packs) {
        if let (Some(total), Some(used)) = (
            number(lot.get("totalToken")),
            number(lot.get("consumedToken")),
        ) {
            if used >= 0.0 {
                windows.push(allowance(used, total));
            }
        }
    } else if let Some(token_usage) = token_usage {
        let usage = token_usage
            .get("usage")
            .and_then(Value::as_object)
            .unwrap_or(token_usage);
        let Some(total) = number(usage.get("totalToken")) else {
            return Err(Unavailability::UnreadableReply);
        };
        if total > 0.0 {
            let used = number(usage.get("usedToken"))
                .or_else(|| number(usage.get("availableToken")).map(|left| total - left));
            if let Some(used) = used {
                if used >= 0.0 {
                    windows.push(allowance(used, total));
                }
            }
        }
    }
    if let Some(fuel) = fuel {
        if let Some(window) = fuel_window(fuel, now, clock) {
            windows.push(window);
        }
    }
    if windows.is_empty() {
        return Err(Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    Ok(usage)
}

#[async_trait]
impl UsageProvider for LongCat {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx.trimmed_credential().map(str::to_owned) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        if let Err(reason) = ask(&ctx, USER_PATH, "GET", &cookie).await {
            return ProviderUsage::unavailable(ctx.account, reason);
        }
        let packs = ask(&ctx, PACKS_PATH, "POST", &cookie).await.ok();
        let mut token_usage = None;
        if active_lot(packs.as_ref()).is_none() {
            match ask(&ctx, USAGE_PATH, "GET", &cookie).await {
                Ok(payload) => token_usage = Some(payload),
                Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
            }
        }
        let fuel = ask(&ctx, FUEL_PATH, "GET", &cookie).await.ok();
        let now = ctx.env.clock.now();
        let result = reading(
            packs.as_ref(),
            token_usage.as_ref(),
            fuel.as_ref(),
            ctx.account.clone(),
            now,
            ctx.env.clock.as_ref(),
        );
        result.unwrap_or_else(|reason| ProviderUsage::unavailable(ctx.account, reason))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKS: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/longcat-token-packs.json");
    const FUEL: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/longcat-fuel-packages.json");
    const USAGE: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/longcat-token-usage.json");

    fn fixed_now() -> Instant {
        DateTime::from_timestamp(1_700_000_000, 0).unwrap_or_default()
    }

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::LongCat)
    }

    fn payload_from(text: &str) -> Map<String, Value> {
        payload(text.as_bytes()).unwrap_or_default()
    }

    fn clock() -> pulse_platform::replay::FixedClock {
        pulse_platform::replay::FixedClock::new(fixed_now())
    }

    fn read(
        packs: Option<&Map<String, Value>>,
        usage: Option<&Map<String, Value>>,
        fuel: Option<&Map<String, Value>>,
    ) -> ProviderUsage {
        let clock = clock();
        reading(packs, usage, fuel, account(), fixed_now(), &clock)
            .unwrap_or_else(|reason| ProviderUsage::unavailable(account(), reason))
    }

    // LongCatTests.packs
    #[test]
    fn active_pack_and_fuel() {
        let packs = payload_from(PACKS);
        let fuel = payload_from(FUEL);
        let usage = read(Some(&packs), None, Some(&fuel));
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == account());
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [Kind::Credits, Kind::TopUp]
        );
        assert!((usage.windows[0].used_fraction - 1_212_576.0 / 50_000_000.0).abs() < 1e-12);
        assert!((usage.windows[1].used_fraction - 0.25).abs() < 1e-12);
        assert!(
            usage
                .windows
                .iter()
                .all(|w| w.resets_at.is_none() && !w.reports_length)
        );
        let expiry = usage.windows[1].next_expiry.clone().expect("expiry");
        assert_eq!(expiry.amount, 600.0);
        assert_eq!(
            expiry.at,
            DateTime::from_timestamp(1_750_000_000, 0).unwrap_or_default()
        );
    }

    // LongCatTests.legacy
    #[test]
    fn legacy_usage_without_active_pack() {
        let packs = payload_from(
            r#"{"code":0,"data":{"currentLot":{"totalToken":50000000,"status":"EXPIRED"}}}"#,
        );
        let usage_fixture = payload_from(USAGE);
        let usage = read(Some(&packs), Some(&usage_fixture), None);
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [Kind::Credits]
        );
        assert!((usage.windows[0].used_fraction - 0.24).abs() < 1e-12);
    }

    // LongCatTests.remainder
    #[test]
    fn tokens_left_stand_in_for_used() {
        let usage_fixture = payload_from(
            r#"{"code":0,"data":{"usage":{"totalToken":500000,"availableToken":380000}}}"#,
        );
        let usage = read(None, Some(&usage_fixture), None);
        assert_eq!(usage.windows.len(), 1);
        assert!((usage.windows[0].used_fraction - 0.24).abs() < 1e-12);
    }

    // LongCatTests.missingFigures
    #[test]
    fn missing_figures_are_left_off() {
        let packs = payload_from(
            r#"{"code":0,"data":{"currentLot":{"totalToken":1000,"status":"ACTIVE"}}}"#,
        );
        let fuel = payload_from(
            r#"{"code":0,"data":{"totalQuota":1000,"list":[{"expireTime":1750000000000}]}}"#,
        );
        let usage = read(Some(&packs), None, Some(&fuel));
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // LongCatTests.legacyWithoutTotal
    #[test]
    fn legacy_without_total_is_unreadable() {
        let usage_fixture = payload_from(r#"{"code":0,"data":{"usage":{"usedToken":120000}}}"#);
        let usage = read(None, Some(&usage_fixture), None);
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::UnreadableReply
            }
        );
    }

    // LongCatTests.envelope
    #[test]
    fn envelope_codes() {
        for (json, reason) in [
            (
                r#"{"code":401,"message":"unauthorized"}"#,
                Unavailability::SessionExpired,
            ),
            (r#"{"code":403}"#, Unavailability::SessionExpired),
            (
                r#"{"code":500,"message":"busy"}"#,
                Unavailability::ServerError,
            ),
            (r#"{"code":"x1"}"#, Unavailability::UnreadableReply),
            (r#"{"code":0,"data":[]}"#, Unavailability::UnreadableReply),
            ("<html>", Unavailability::UnreadableReply),
        ] {
            assert_eq!(payload(json.as_bytes()), Err(reason));
        }
    }

    // LongCatTests.success
    #[test]
    fn envelope_success_hands_data() {
        let payload = payload(br#"{"code":0,"data":{"name":"Leo"}}"#).expect("payload");
        assert_eq!(payload.get("name").and_then(Value::as_str), Some("Leo"));
    }

    // LongCatTests.dates
    #[test]
    fn expiry_dates() {
        let clock = clock();
        let seconds = serde_json::json!(1_760_000_000);
        let millis = serde_json::json!(1_760_000_000_000_i64);
        let expected = DateTime::from_timestamp(1_760_000_000, 0).unwrap_or_default();
        assert_eq!(date(Some(&seconds), &clock), Some(expected));
        assert_eq!(date(Some(&millis), &clock), Some(expected));
        assert!(date(Some(&serde_json::json!("2025-10-09T12:00:00.500Z")), &clock).is_some());
        assert_eq!(
            date(Some(&serde_json::json!("2025-10-09 12:00:00")), &clock),
            DateTime::parse_from_rfc3339("2025-10-09T12:00:00Z")
                .ok()
                .map(|date| date.with_timezone(&Utc))
        );
        assert_eq!(date(Some(&serde_json::json!("soon")), &clock), None);
    }

    // LongCatTests.cookies
    #[test]
    fn named_cookies_only() {
        fn keep(header: &str, names: &[&str]) -> Option<String> {
            let first = *names.first()?;
            let required: Vec<&str> = first.split('|').collect();
            let patterns: Vec<&str> = names.iter().flat_map(|name| name.split('|')).collect();
            let matches = |name: &str, pattern: &str| {
                if let Some(prefix) = pattern.strip_suffix('*') {
                    !prefix.is_empty() && name.starts_with(prefix) && name.len() > prefix.len()
                } else {
                    name == pattern
                }
            };
            let mut pairs: Vec<(String, String)> = Vec::new();
            for part in header.split(';') {
                let trimmed =
                    part.trim_matches(|c: char| c.is_whitespace() && c != '\n' && c != '\r');
                let Some((name, value)) = trimmed.split_once('=') else {
                    continue;
                };
                if !value.is_empty() && patterns.iter().any(|pattern| matches(name, pattern)) {
                    pairs.push((name.to_owned(), value.to_owned()));
                }
            }
            if !pairs
                .iter()
                .any(|(name, _)| required.iter().any(|pattern| matches(name, pattern)))
            {
                return None;
            }
            let mut seen = std::collections::BTreeSet::new();
            let kept: Vec<String> = pairs
                .into_iter()
                .filter(|(name, _)| seen.insert(name.clone()))
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            (!kept.is_empty()).then(|| kept.join("; "))
        }
        assert_eq!(
            keep(
                "passport_token=t; uid=42; _ga=x",
                &["passport_token", "uid"]
            )
            .as_deref(),
            Some("passport_token=t; uid=42")
        );
        assert_eq!(keep("uid=42", &["passport_token", "uid"]), None);
    }
}

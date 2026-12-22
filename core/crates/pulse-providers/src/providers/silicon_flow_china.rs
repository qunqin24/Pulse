use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, CreditAmount, Instant, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource,
};
use pulse_platform::{Headers, Request};
use serde_json::Value;

pub struct SiliconFlowChina;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::SiliconFlowChina,
    display_name: "SiliconFlow (China)",
    billing: Billing::Api,
    icon_resource: "siliconcloud",
    credential: Credential::SessionCookie {
        host: "siliconflow.cn",
        cookies: &["__SF_auth.session-token|__SF_auth.session-token.*"],
    },
    brand_colour: Some(0x6E29F5),
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "siliconflow-china",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const BILLING: &str = "https://cloud.siliconflow.cn/me/expensebill";
const WALLET: &str = "https://cloud.siliconflow.cn/walletd-server/api/v1/subject/profile/peek";
const CURRENCY: &str = "CNY";
const COOKIES: &[&str] = &["__SF_auth.session-token|__SF_auth.session-token.*"];

#[async_trait]
impl UsageProvider for SiliconFlowChina {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx.trimmed_credential().and_then(cookie_header) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };

        let mut page = Request::get(BILLING);
        page.headers.insert("Cookie".into(), cookie.clone());
        page.headers.insert("Accept".into(), "text/html".into());
        let reply = match ctx.env.http.send(page).await {
            Ok(reply) => reply,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let raw_subject = header(&reply.headers, "x-subject-id").map(str::to_owned);
        if let Err(reason) = profile_http::classify(reply, Unavailability::SessionExpired) {
            return ProviderUsage::unavailable(ctx.account, reason);
        }
        let Some(subject) = subject_id(raw_subject.as_deref()) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::UnreadableReply);
        };

        let mut peek = Request::get(WALLET);
        peek.headers.insert("Cookie".into(), cookie);
        peek.headers
            .insert("Accept".into(), "application/json".into());
        peek.headers.insert("Referer".into(), BILLING.into());
        peek.headers.insert("x-subject-id".into(), subject);
        let reply = match ctx.env.http.send(peek).await {
            Ok(reply) => reply,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let data = match profile_http::classify(reply, Unavailability::SessionExpired) {
            Ok(data) => data,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        match reading(&data, &ctx.account, ctx.env.clock.now()) {
            Ok(usage) => usage,
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

fn header<'a>(headers: &'a Headers, name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn cookie_header(saved: &str) -> Option<String> {
    let mut header = saved.trim();
    if !header.chars().all(|c| (32..=126).contains(&(c as u32))) {
        return None;
    }
    if header
        .as_bytes()
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"cookie:"))
    {
        header = header[7..].trim_matches(' ');
    }
    keep_cookies(header, COOKIES)
}

fn keep_cookies(header: &str, names: &[&str]) -> Option<String> {
    let first = names.first()?;
    let required: Vec<&str> = first.split('|').collect();
    let patterns: Vec<&str> = names.iter().flat_map(|name| name.split('|')).collect();
    let matches = |name: &str, pattern: &str| {
        if let Some(prefix) = pattern.strip_suffix('*') {
            !prefix.is_empty()
                && name.starts_with(prefix)
                && name.chars().count() > prefix.chars().count()
        } else {
            name == pattern
        }
    };
    let pairs: Vec<(String, String)> = header
        .split(';')
        .filter(|part| !part.is_empty())
        .filter_map(|part| {
            let trimmed = part.trim();
            let (name, value) = trimmed.split_once('=')?;
            let allowed = patterns.iter().any(|pattern| matches(name, pattern));
            (allowed && !value.is_empty()).then(|| (name.to_owned(), value.to_owned()))
        })
        .collect();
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
    Some(kept.join("; "))
}

fn subject_id(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    if value.is_empty() || value.chars().count() > 128 {
        return None;
    }
    value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        .then(|| value.to_owned())
}

fn reading(
    data: &[u8],
    account: &AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    let root: Value = serde_json::from_slice(data).map_err(|_| Unavailability::UnreadableReply)?;
    let root = root.as_object().ok_or(Unavailability::UnreadableReply)?;
    let code = match root.get("code") {
        Some(Value::Number(number)) => number.as_f64().map(|n| n.trunc() as i64),
        _ => None,
    }
    .ok_or(Unavailability::UnreadableReply)?;
    if code != 20_000 {
        return Err(Unavailability::ServerError);
    }
    let balance = root
        .get("data")
        .and_then(Value::as_object)
        .and_then(|data| data.get("financialInfo"))
        .and_then(Value::as_object)
        .and_then(|financial| financial.get("balance"))
        .and_then(yuan)
        .ok_or(Unavailability::UnreadableReply)?;

    let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(now));
    usage.has_balance = true;
    usage.credit_remaining = Some(CreditAmount {
        amount: balance,
        currency: CURRENCY.into(),
    });
    Ok(usage)
}

fn yuan(value: &Value) -> Option<f64> {
    let text = value.as_str()?;
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || digits.len() > 30 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let units: i128 = text.parse().ok()?;
    let negative = units < 0;
    let abs = units.unsigned_abs();
    let whole = abs / 1_000_000_000_000;
    let frac = abs % 1_000_000_000_000;
    let mut decimal = String::new();
    if negative {
        decimal.push('-');
    }
    decimal.push_str(&whole.to_string());
    if frac != 0 {
        let digits = format!("{frac:012}");
        let trimmed = digits.trim_end_matches('0');
        decimal.push('.');
        decimal.push_str(trimmed);
    }
    let amount: f64 = decimal.parse().ok()?;
    (amount.is_finite()).then_some(amount)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> AccountKey {
        AccountKey::primary(ProviderId::SiliconFlowChina)
    }

    // SiliconFlowChinaTests.amounts
    #[test]
    fn converts_units_exactly() {
        for (text, expected) in [
            ("0", 0.0),
            ("12500000000000", 12.5),
            ("-1500000000000", -1.5),
            ("1", 0.000_000_000_001),
            ("98765432100000000000000", 98_765_432_100.0),
        ] {
            assert_eq!(yuan(&Value::String(text.into())), Some(expected), "{text}");
        }
    }

    // SiliconFlowChinaTests.unreadable
    #[test]
    fn unreadable_balances() {
        for body in [
            "not json",
            "{}",
            r#"{"code":20000,"data":{}}"#,
            r#"{"code":20000,"data":{"financialInfo":{"balance":""}}}"#,
            r#"{"code":20000,"data":{"financialInfo":{"balance":"1.5"}}}"#,
            r#"{"code":20000,"data":{"financialInfo":{"balance":12}}}"#,
            r#"{"code":20000,"data":{"financialInfo":{"balance":null}}}"#,
            r#"{"code":"20000","data":{"financialInfo":{"balance":"1"}}}"#,
        ] {
            assert!(matches!(
                reading(
                    body.as_bytes(),
                    &key(),
                    chrono::DateTime::from_timestamp(0, 0).unwrap()
                ),
                Err(Unavailability::UnreadableReply)
            ));
        }
    }

    // SiliconFlowChinaTests.pastedHeader
    #[test]
    fn keeps_session_cookie_only() {
        assert_eq!(
            cookie_header("Cookie: _ga=1; __SF_auth.session-token=abc; other=2").as_deref(),
            Some("__SF_auth.session-token=abc")
        );
        assert_eq!(
            cookie_header("__SF_auth.session-token.0=a; __SF_auth.session-token.1=b; _ga=1")
                .as_deref(),
            Some("__SF_auth.session-token.0=a; __SF_auth.session-token.1=b")
        );
        assert_eq!(cookie_header("__SF_auth.session-token=a\nb"), None);
        assert_eq!(cookie_header("_ga=1"), None);
    }

    // SiliconFlowChinaTests.profile
    #[test]
    fn profile_metadata() {
        let Credential::SessionCookie { host, cookies } = META.credential else {
            panic!("expected browser session");
        };
        assert_eq!(host, "siliconflow.cn");
        assert_eq!(cookies, COOKIES);
        assert!(matches!(META.billing, Billing::Api));
        assert!(META.reports_spendable_balance);
        assert_eq!(META.display_name, "SiliconFlow (China)");
    }
}

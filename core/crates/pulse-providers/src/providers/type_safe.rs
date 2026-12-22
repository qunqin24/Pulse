use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use pulse_model::{
    AccountKey, CreditAmount, Instant, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource,
};
use pulse_platform::{Env, LaunchMemo, Request, Response};
use regex::Regex;
use serde_json::{Map, Value};
use std::time::Duration;
use url::Url;

pub struct TypeSafe;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::TypeSafe,
    display_name: "TypeSafe",
    billing: Billing::Api,
    icon_resource: "extension",
    credential: Credential::SessionCookie {
        host: "console.typesafe.ai",
        cookies: &[],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "typesafe",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ORIGIN: &str = "https://console.typesafe.ai";
const BILLING: &str = "https://console.typesafe.ai/settings/billing";
const ACTION_LIFETIME_HOURS: i64 = 12;
const MAXIMUM_CHUNKS: usize = 60;
const ACTION_KEY: &str = "typeSafe.action";
const FOUND_AT_KEY: &str = "typeSafe.foundAt";

#[async_trait]
impl UsageProvider for TypeSafe {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx
            .trimmed_credential()
            .map(cookie_header)
            .filter(|cookie| !cookie.is_empty())
        else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let now = ctx.env.clock.now();
        let memo = ctx.env.memo.as_ref();
        let mut discovered = false;
        let mut action = match cached_action(memo, now) {
            Some(action) => action,
            None => match discover_action(&cookie, ctx.env).await {
                Ok(found) => {
                    discovered = true;
                    remember_action(memo, Some(&found), now);
                    found
                }
                Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
            },
        };

        let mut reply = post(&action, &cookie, ctx.env).await;
        if let Ok(answer) = &reply {
            if answer.status == 404 && !discovered {
                remember_action(memo, None, now);
                match discover_action(&cookie, ctx.env).await {
                    Ok(found) => {
                        action = found;
                    }
                    Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
                }
                remember_action(memo, Some(&action), now);
                reply = post(&action, &cookie, ctx.env).await;
            }
        }

        let answer = match reply {
            Ok(answer) => answer,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let data = match profile_http::classify(answer, Unavailability::SessionExpired) {
            Ok(data) => data,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        match reading(&data, &ctx.account, now) {
            Ok(usage) => usage,
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

fn timestamp(at: Instant) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn cached_action(memo: &dyn LaunchMemo, now: Instant) -> Option<String> {
    let action = memo.get(ACTION_KEY)?;
    let found_at = memo
        .get(FOUND_AT_KEY)
        .and_then(|text| DateTime::parse_from_rfc3339(&text).ok())
        .map(|at| at.with_timezone(&Utc))?;
    (now.signed_duration_since(found_at) < TimeDelta::hours(ACTION_LIFETIME_HOURS))
        .then_some(action)
}

fn remember_action(memo: &dyn LaunchMemo, action: Option<&str>, now: Instant) {
    match action {
        Some(action) => {
            memo.set(ACTION_KEY, Some(action.to_owned()));
            memo.set(FOUND_AT_KEY, Some(timestamp(now)));
        }
        None => {
            memo.set(ACTION_KEY, None);
            memo.set(FOUND_AT_KEY, None);
        }
    }
}

fn trim_whitespaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
            )
    })
}

fn cookie_header(pasted: &str) -> String {
    let trimmed = pasted.trim();
    if !trimmed
        .as_bytes()
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"cookie:"))
    {
        return trimmed.to_owned();
    }
    trim_whitespaces(&trimmed[7..]).to_owned()
}

async fn post(action: &str, cookie: &str, env: &Env) -> Result<Response, Unavailability> {
    let mut request = Request::get(BILLING);
    request.method = "POST".into();
    request.headers.insert("Cookie".into(), cookie.into());
    request.headers.insert("Origin".into(), ORIGIN.into());
    request.headers.insert("Next-Action".into(), action.into());
    request
        .headers
        .insert("Accept".into(), "text/x-component".into());
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    request.body = Some(b"[]".to_vec());
    request.timeout = Duration::from_secs(15);
    env.http
        .send(request)
        .await
        .map_err(|_| Unavailability::Unreachable)
}

async fn discover_action(cookie: &str, env: &Env) -> Result<String, Unavailability> {
    let mut request = Request::get(BILLING);
    request.headers.insert("Cookie".into(), cookie.into());
    request.headers.insert("Accept".into(), "text/html".into());
    request.timeout = Duration::from_secs(15);
    let reply = env
        .http
        .send(request)
        .await
        .map_err(|_| Unavailability::Unreachable)?;
    let data = profile_http::classify(reply, Unavailability::SessionExpired)?;
    let page = String::from_utf8_lossy(&data);
    if is_login_landing(&page) {
        return Err(Unavailability::SessionExpired);
    }

    for chunk in chunk_urls(&page) {
        let mut request = Request::get(chunk);
        request.timeout = Duration::from_secs(5);
        let reply = match env.http.send(request).await {
            Ok(reply) => reply,
            Err(_) => continue,
        };
        if reply.status == 429 {
            return Err(Unavailability::RateLimited);
        }
        if reply.status >= 500 {
            return Err(Unavailability::ServerError);
        }
        if !(200..300).contains(&reply.status) {
            continue;
        }
        let script = String::from_utf8_lossy(&reply.body);
        if let Some(id) = action_id(&script) {
            return Ok(id);
        }
    }
    Err(Unavailability::UnreadableReply)
}

fn is_login_landing(body: &str) -> bool {
    let pattern =
        r#"(?:\\?)"\(auth\)(?:\\?)",\x7b(?:\\?)"children(?:\\?)":\x5b(?:\\?)"login(?:\\?)""#;
    Regex::new(pattern).is_ok_and(|regex| regex.is_match(body))
}

fn chunk_urls(html: &str) -> Vec<String> {
    let Ok(pattern) = Regex::new(r#"(?i)<script\b[^>]*\bsrc=["']([^"']+)["'][^>]*>"#) else {
        return vec![];
    };
    let Ok(js_pattern) = Regex::new(r#"(?i)\.js($|\?)"#) else {
        return vec![];
    };
    let mut urls: Vec<String> = vec![];
    for captures in pattern.captures_iter(html) {
        if urls.len() >= MAXIMUM_CHUNKS {
            break;
        }
        let Some(source) = captures.get(1).map(|m| m.as_str()) else {
            continue;
        };
        let absolute = if source.starts_with('/') && !source.starts_with("//") {
            format!("{ORIGIN}{source}")
        } else {
            source.to_owned()
        };
        if !absolute.starts_with(&format!("{ORIGIN}/"))
            || !js_pattern.is_match(&absolute)
            || Url::parse(&absolute).is_err()
            || urls.iter().any(|url| url == &absolute)
        {
            continue;
        }
        urls.push(absolute);
    }
    urls
}

fn action_id(script: &str) -> Option<String> {
    let pattern = r#"(?i)"([0-9a-f]{40,})"[^)]{0,150}"getBillingOverviewResult""#;
    let regex = Regex::new(pattern).ok()?;
    let captures = regex.captures(script)?;
    captures.get(1).map(|m| m.as_str().to_owned())
}

fn is_newline(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

fn reading(
    data: &[u8],
    account: &AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    let body = String::from_utf8_lossy(data);
    if is_login_landing(&body) {
        return Err(Unavailability::SessionExpired);
    }
    let mut result: Option<Map<String, Value>> = None;
    for line in body.split(is_newline).filter(|line| !line.is_empty()) {
        let Some(colon) = line.find(':') else {
            continue;
        };
        if colon == 0 {
            continue;
        }
        let Some(rest) = line.get(colon + 1..) else {
            continue;
        };
        let Ok(Value::Object(object)) = serde_json::from_str::<Value>(rest) else {
            continue;
        };
        if object.contains_key("ok") {
            result = Some(object);
            break;
        }
    }
    let result = result.ok_or(Unavailability::UnreadableReply)?;
    if result.get("ok") != Some(&Value::Bool(true)) {
        return Err(Unavailability::ServerError);
    }
    let billing = result
        .get("data")
        .and_then(Value::as_object)
        .and_then(|data| data.get("billing"))
        .and_then(Value::as_object)
        .ok_or(Unavailability::UnreadableReply)?;
    let balance = billing
        .get("balance")
        .and_then(|value| match value {
            Value::Number(number) => number.as_f64(),
            _ => None,
        })
        .filter(|balance| balance.is_finite())
        .ok_or(Unavailability::UnreadableReply)?;
    let plan = billing
        .get("plan")
        .and_then(Value::as_str)
        .and_then(plan_name);

    let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(now));
    usage.plan = plan;
    usage.has_balance = true;
    usage.credit_remaining = Some(CreditAmount {
        amount: balance,
        currency: "USD".into(),
    });
    Ok(usage)
}

fn plan_name(raw: &str) -> Option<String> {
    let trimmed = trim_whitespaces(raw);
    if trimmed == "free_plan" {
        return Some("Free".into());
    }
    let words: Vec<String> = trimmed
        .split(['_', '-'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            let first = chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>())
                .unwrap_or_default();
            format!("{}{}", first, chars.as_str().to_lowercase())
        })
        .collect();
    if words.is_empty() {
        None
    } else {
        Some(words.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::MemoryMemo;

    // TypeSafeTests.loginLanding
    #[test]
    fn detects_login_landing() {
        let landing = r#"<script>self.__next_f.push([1,"0:{\"f\":[[[\"\",{\"children\":[\"(auth)\",{\"children\":[\"login\",{\"children\":[\"__PAGE__\",{}]}]}]}]]}"])</script>"#;
        assert!(is_login_landing(landing));
        assert!(is_login_landing(r#"["(auth)",{"children":["login""#));
        assert!(!is_login_landing(
            r#"["(dashboard)",{"children":["settings""#
        ));
        assert!(matches!(
            reading(
                landing.as_bytes(),
                &AccountKey::primary(ProviderId::TypeSafe),
                DateTime::from_timestamp(0, 0).unwrap()
            ),
            Err(Unavailability::SessionExpired)
        ));
    }

    // TypeSafeTests.chunks
    #[test]
    fn keeps_own_script_chunks() {
        let page = r#"<script src="/_next/static/chunks/a.js"></script>
        <script async src='https://console.typesafe.ai/_next/static/chunks/b.js?v=2'></script>
        <script src="/_next/static/chunks/a.js"></script>
        <script src="https://cdn.example.com/evil.js"></script>
        <script src="//console.typesafe.ai.example.com/x.js"></script>
        <script src="/styles.css"></script>"#;
        assert_eq!(
            chunk_urls(page),
            [
                "https://console.typesafe.ai/_next/static/chunks/a.js",
                "https://console.typesafe.ai/_next/static/chunks/b.js?v=2",
            ]
        );
    }

    // TypeSafeTests.actionID
    #[test]
    fn finds_action_id() {
        let id = "f".repeat(40);
        let script = format!(
            r#"x("{id}",c.callServer,void 0,c.findSourceMapURL,"getBillingOverviewResult")"#
        );
        assert_eq!(action_id(&script), Some(id));
        assert_eq!(action_id(r#""abc123","getBillingOverviewResult""#), None);
        assert_eq!(action_id("console.log('fixture')"), None);
    }

    // TypeSafeTests.pasted
    #[test]
    fn strips_cookie_header_name() {
        assert_eq!(cookie_header("Cookie: a=1; b=2"), "a=1; b=2");
        assert_eq!(cookie_header(" a=1 "), "a=1");
        assert_eq!(cookie_header("Cookie: "), "");
    }

    // TypeSafeTests.balance, TypeSafeTests.zero, TypeSafeTests.failed
    #[test]
    fn reads_balance_and_plan() {
        let fixture =
            include_str!("../../../../../Tests/PulseTests/Fixtures/typesafe-billing-result.json");
        let reply = format!("0:{{\"a\":\"$@1\"}}\n1:{fixture}");
        let usage = reading(
            reply.as_bytes(),
            &AccountKey::primary(ProviderId::TypeSafe),
            DateTime::from_timestamp(0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(usage.plan.as_deref(), Some("Free"));
        assert_eq!(usage.credit_remaining.as_ref().unwrap().amount, 4.98);
        assert_eq!(usage.credit_remaining.as_ref().unwrap().currency, "USD");
        assert!(usage.has_balance);
        assert!(usage.windows.is_empty());

        let zero =
            br#"1:{"ok":true,"data":{"billing":{"balance":0,"spent":3,"plan":"pro_monthly"}}}"#;
        let usage = reading(
            zero,
            &AccountKey::primary(ProviderId::TypeSafe),
            DateTime::from_timestamp(0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(usage.credit_remaining.as_ref().unwrap().amount, 0.0);
        assert_eq!(usage.plan.as_deref(), Some("Pro Monthly"));

        assert!(matches!(
            reading(
                br#"1:{"ok":false}"#,
                &AccountKey::primary(ProviderId::TypeSafe),
                DateTime::from_timestamp(0, 0).unwrap()
            ),
            Err(Unavailability::ServerError)
        ));
    }

    // TypeSafeTests.balance's plan naming
    #[test]
    fn names_plans() {
        assert_eq!(plan_name("free_plan").as_deref(), Some("Free"));
        assert_eq!(plan_name("pro-monthly").as_deref(), Some("Pro Monthly"));
        assert_eq!(plan_name("  "), None);
    }

    // TypeSafeTests.discovery
    #[test]
    fn keeps_action_for_twelve_hours() {
        let memo = MemoryMemo::default();
        let start = DateTime::parse_from_rfc3339("2026-05-20T08:00:00.000Z")
            .unwrap()
            .with_timezone(&Utc);
        remember_action(&memo, Some("action"), start);
        assert_eq!(cached_action(&memo, start), Some("action".into()));
        assert_eq!(
            cached_action(&memo, start + TimeDelta::seconds(60 * 60 * 12 - 1)),
            Some("action".into())
        );
        assert_eq!(cached_action(&memo, start + TimeDelta::hours(12)), None);
        remember_action(&memo, None, start);
        assert!(memo.snapshot().is_empty());
    }
}

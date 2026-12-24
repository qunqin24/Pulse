//! Muse (muse.ai) has no usage API. The figures come from the settings
//! dialog's Next.js server action, whose id changes with every deploy.

use crate::providers::{helmcode, qoder};
use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::{Env, LaunchMemo, Request, Response};
use regex::Regex;
use serde_json::{Map, Value};
use std::{future::Future, pin::Pin, task::Poll, time::Duration};

pub struct Muse;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Muse,
    display_name: "Muse",
    billing: Billing::Subscription,
    icon_resource: "muse",
    credential: Credential::SessionCookie {
        host: "muse.ai",
        cookies: &["(whole session)"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "muse",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ORIGIN: &str = "https://muse.ai";
const HOME: &str = "https://muse.ai/";
/// muse.ai refuses server actions that do not look like a browser's.
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
const ACTION_LIFETIME_HOURS: i64 = 12;
const MAXIMUM_PAGE_CHUNKS: usize = 192;
const MAXIMUM_SETTINGS_CHUNKS: usize = 32;
const CHUNK_BATCH: usize = 8;
const MAXIMUM_SEARCHED_BYTES: usize = 12 * 1_024 * 1_024;
const ACTION_KEY: &str = "muse.action";
const FOUND_AT_KEY: &str = "muse.foundAt";

#[async_trait]
impl UsageProvider for Muse {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let now = ctx.env.clock.now();
        match read(&ctx, now).await {
            Ok(usage) => usage,
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

async fn read(ctx: &FetchContext<'_>, now: Instant) -> Result<ProviderUsage, Unavailability> {
    let cookie = ctx
        .trimmed_credential()
        .and_then(cookie_header)
        .ok_or(Unavailability::SessionMissing)?;
    let memo = ctx.env.memo.as_ref();
    let mut discovered = false;
    let mut action = match cached_action(memo, now) {
        Some(action) => action,
        None => {
            discovered = true;
            discover_action(&cookie, ctx.env).await?
        }
    };

    let mut reply = post(&action, &cookie, ctx.env).await;
    // A redeployed site refuses the old id. The new one is looked for once.
    if !discovered && reply.as_ref().is_ok_and(needs_rediscovery) {
        remember(memo, None, now);
        action = discover_action(&cookie, ctx.env).await?;
        reply = post(&action, &cookie, ctx.env).await;
    }

    let answer = reply?;
    if is_signed_out(&answer) {
        return Err(Unavailability::SessionExpired);
    }
    // A fresh id refused the same way means the action changed shape.
    if needs_rediscovery(&answer) {
        return Err(Unavailability::UnreadableReply);
    }
    let data = profile_http::classify(answer, Unavailability::SessionExpired)?;
    let usage = reading(&data, &ctx.account, now)?;
    // Only an id that just answered is kept.
    remember(memo, Some(&action), now);
    Ok(usage)
}

fn cached_action(memo: &dyn LaunchMemo, now: Instant) -> Option<String> {
    let action = memo.get(ACTION_KEY)?;
    let found_at = DateTime::parse_from_rfc3339(&memo.get(FOUND_AT_KEY)?)
        .ok()?
        .with_timezone(&Utc);
    (now.signed_duration_since(found_at) < TimeDelta::hours(ACTION_LIFETIME_HOURS))
        .then_some(action)
}

fn remember(memo: &dyn LaunchMemo, action: Option<&str>, now: Instant) {
    memo.set(ACTION_KEY, action.map(str::to_owned));
    memo.set(
        FOUND_AT_KEY,
        action.map(|_| now.to_rfc3339_opts(SecondsFormat::Millis, true)),
    );
}

/// The saved sign-in as the header for muse.ai, kept to the site's own cookies.
fn cookie_header(saved: &str) -> Option<String> {
    let header = helmcode::session_header(saved, HOME)?;
    if !header.chars().all(|c| (' '..='~').contains(&c)) {
        return None;
    }
    qoder::normalize_cookie(&header).ok()
}

async fn post(action: &str, cookie: &str, env: &Env) -> Result<Response, Unavailability> {
    let mut request = Request::get(HOME);
    request.method = "POST".into();
    request.body = Some(br#"[{"includeAgreement":true}]"#.to_vec());
    for (name, value) in [
        ("Cookie", cookie),
        ("Accept", "text/x-component"),
        ("Next-Action", action),
        ("Origin", ORIGIN),
        ("Sec-Fetch-Site", "same-origin"),
        ("Sec-Fetch-Mode", "cors"),
        ("Sec-Fetch-Dest", "empty"),
        ("Content-Type", "text/plain;charset=UTF-8"),
        ("User-Agent", USER_AGENT),
    ] {
        request.headers.insert(name.into(), value.into());
    }
    request.timeout = Duration::from_secs(15);
    env.http
        .send(request)
        .await
        .map_err(|_| Unavailability::Unreachable)
}

fn signed_out_body(body: &str) -> bool {
    body.replace("\\\"", "\"")
        .contains(r#""prelude":{"user":{"kind":"loggedOut""#)
}

/// Refused, sent to the sign-in host, or a page that says it is signed out.
fn is_signed_out(reply: &Response) -> bool {
    matches!(reply.status, 401 | 403)
        || reply.headers.iter().any(|(name, to)| {
            name.eq_ignore_ascii_case("location") && to.starts_with("https://auth.muse.ai/")
        })
        || signed_out_body(&String::from_utf8_lossy(&reply.body))
}

fn needs_rediscovery(reply: &Response) -> bool {
    !is_signed_out(reply) && matches!(reply.status, 400 | 404 | 409)
}

async fn discover_action(cookie: &str, env: &Env) -> Result<String, Unavailability> {
    let mut request = Request::get(HOME);
    request.headers.insert("Cookie".into(), cookie.into());
    request.headers.insert("Accept".into(), "text/html".into());
    request
        .headers
        .insert("User-Agent".into(), USER_AGENT.into());
    request.timeout = Duration::from_secs(15);
    let reply = env
        .http
        .send(request)
        .await
        .map_err(|_| Unavailability::Unreachable)?;
    if is_signed_out(&reply) {
        return Err(Unavailability::SessionExpired);
    }
    let data = profile_http::classify(reply, Unavailability::SessionExpired)?;
    let page = String::from_utf8_lossy(&data);

    // The action is in a page chunk, or in the lazy settings module that a
    // loader row lists.
    let mut paths = chunk_paths(&page);
    paths.truncate(MAXIMUM_PAGE_CHUNKS);
    let mut searched = String::new();
    let mut loader = None;
    for batch in paths.chunks(CHUNK_BATCH) {
        let texts = fetch_chunks(batch, env).await;
        if let Some(id) = texts.iter().find_map(|text| action_id(text)) {
            return Ok(id);
        }
        if loader.is_some() {
            continue;
        }
        searched.push_str(&texts.join("\n"));
        if searched.len() > MAXIMUM_SEARCHED_BYTES {
            return Err(Unavailability::UnreadableReply);
        }
        loader = settings_loader(&searched);
    }

    let mut paths = loader.map_or_else(Vec::new, |row| chunk_paths(&row));
    paths.truncate(MAXIMUM_SETTINGS_CHUNKS);
    for batch in paths.chunks(CHUNK_BATCH) {
        let texts = fetch_chunks(batch, env).await;
        if let Some(id) = texts.iter().find_map(|text| action_id(text)) {
            return Ok(id);
        }
    }
    Err(Unavailability::UnreadableReply)
}

/// The site's public scripts, asked for together and without the cookie. One
/// that does not answer is empty text.
async fn fetch_chunks(paths: &[String], env: &Env) -> Vec<String> {
    let requests = paths
        .iter()
        .map(|path| {
            let mut request = Request::get(format!("{ORIGIN}{path}"));
            request.headers.insert("Accept".into(), "*/*".into());
            request
                .headers
                .insert("User-Agent".into(), USER_AGENT.into());
            request.timeout = Duration::from_secs(5);
            Box::pin(async move {
                match env.http.send(request).await {
                    Ok(reply) if reply.status == 200 => {
                        String::from_utf8_lossy(&reply.body).into_owned()
                    }
                    _ => String::new(),
                }
            }) as Pin<Box<dyn Future<Output = String> + Send + '_>>
        })
        .collect();
    join_all(requests).await
}

/// Runs them side by side, polled and so started in the order given.
async fn join_all(
    mut running: Vec<Pin<Box<dyn Future<Output = String> + Send + '_>>>,
) -> Vec<String> {
    let mut texts: Vec<Option<String>> = running.iter().map(|_| None).collect();
    std::future::poll_fn(|context| {
        for (future, text) in running.iter_mut().zip(&mut texts) {
            if text.is_none()
                && let Poll::Ready(value) = future.as_mut().poll(context)
            {
                *text = Some(value);
            }
        }
        if texts.iter().all(Option::is_some) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    texts.into_iter().flatten().collect()
}

fn chunk_paths(text: &str) -> Vec<String> {
    let Ok(pattern) = Regex::new(r"static/(?:immutable/)?chunks/[\w~.-]+\.js") else {
        return Vec::new();
    };
    let mut paths: Vec<String> = Vec::new();
    for found in pattern.find_iter(text) {
        let path = format!("/_next/{}", found.as_str());
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// The id written just before the action's name. `fetchSubscriptionPlansAction`
/// is another action.
fn action_id(script: &str) -> Option<String> {
    let pattern = Regex::new(r#""([0-9a-f]{40,})",[^"]{0,200}"fetchSubscriptionAction""#).ok()?;
    Some(pattern.captures(script)?.get(1)?.as_str().to_owned())
}

/// The file list of the settings module's loader row.
fn settings_loader(text: &str) -> Option<String> {
    let preload = Regex::new(r"\.A\((\d+)\)\.then\(\(\{[^}]*Settings").ok()?;
    let module = preload.captures(text)?.get(1)?.as_str();
    let loader = Regex::new(&format!(
        r"[,\{{\[]{module},\w+=>\{{\w+\.v\(\w+=>Promise\.all\(\[([^\]]*)"
    ))
    .ok()?;
    Some(loader.captures(text)?.get(1)?.as_str().to_owned())
}

/// A figure stated as a number; anything else is no figure.
fn figure(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64().filter(|n| n.is_finite()),
        _ => None,
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    let trimmed = value?.as_str()?.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// A reset in Unix seconds, within a range a date can be.
fn date(value: Option<&Value>) -> Option<Instant> {
    let seconds = figure(value).filter(|s| *s > 0.0 && *s < 4_102_444_800.0)?;
    DateTime::from_timestamp_micros((seconds * 1_000_000.0).round() as i64)
}

/// `0% used (1B tokens left)` as `1B tokens left`.
fn tokens_left(label: Option<&str>) -> Option<String> {
    let pattern = Regex::new(r"\(([^()]+ tokens left)\)").ok()?;
    Some(pattern.captures(label?)?.get(1)?.as_str().to_owned())
}

/// Dollars with cents and grouped thousands.
fn dollars(amount: f64) -> String {
    let text = format!("{amount:.2}");
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("${grouped}.{cents}")
}

/// Each line is `id:payload`; the subscription is in the one whose `success`
/// is true.
fn reading(
    data: &[u8],
    account: &AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    let body = String::from_utf8_lossy(data);
    if signed_out_body(&body) {
        return Err(Unavailability::SessionExpired);
    }
    let mut subscription: Option<Map<String, Value>> = None;
    for line in body.split([
        '\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}',
    ]) {
        let Some((id, payload)) = line.split_once(':') else {
            continue;
        };
        if !id.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(Value::Object(mut object)) = serde_json::from_str::<Value>(payload) else {
            continue;
        };
        let success = object.get("success");
        if success != Some(&Value::Bool(true)) && success.and_then(Value::as_f64) != Some(1.0) {
            continue;
        }
        subscription = match object.remove("subscription") {
            Some(Value::Object(found)) => Some(found),
            _ => None,
        };
    }
    let subscription = subscription.ok_or(Unavailability::UnreadableReply)?;
    let usage_part = subscription
        .get("usage")
        .and_then(Value::as_object)
        .ok_or(Unavailability::UnreadableReply)?;
    let percent = figure(usage_part.get("percentUsed")).ok_or(Unavailability::UnreadableReply)?;

    let fraction = percent.clamp(0.0, 100.0) / 100.0;
    let mut week = UsageWindow::new(
        "muse.weekly",
        Kind::Weekly,
        fraction,
        7 * 86_400,
        date(usage_part.get("resetsAt")),
    );
    week.is_exhausted = fraction >= 1.0;
    let mut windows = vec![week];

    // Additional tokens never expire and are spent after the week's. The
    // balance is in micro-dollars.
    let mut balance = None;
    if let (Some(left), Some(total)) = (
        figure(subscription.get("topupBalance")),
        figure(subscription.get("topupTotal")),
    ) && total > 0.0
        && left >= 0.0
    {
        let mut extra = UsageWindow::new(
            "muse.topup",
            Kind::TopUp,
            ((total - left) / total).clamp(0.0, 1.0),
            // A sort key alone.
            30 * 86_400,
            None,
        );
        extra.reports_length = false;
        extra.is_exhausted = left <= 0.0;
        windows.push(extra);
        balance = Some(
            tokens_left(
                subscription
                    .get("topupRowValueLabel")
                    .and_then(Value::as_str),
            )
            .unwrap_or_else(|| dollars(left / 1_000_000.0)),
        );
    }

    let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(now));
    usage.windows = windows;
    usage.plan = text(subscription.get("tier").and_then(|tier| tier.get("name")))
        .or_else(|| text(subscription.get("usageRowLabel")));
    usage.has_balance = balance.is_some();
    usage.cached_balance_text = balance;
    Ok(usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_body(body: &str) -> Result<ProviderUsage, Unavailability> {
        reading(
            body.as_bytes(),
            &AccountKey::primary(ProviderId::Muse),
            DateTime::from_timestamp(1_790_000_000, 0).unwrap_or_default(),
        )
    }

    // MuseTests.subscription
    #[test]
    fn weekly_and_additional_tokens() {
        let fixture =
            include_str!("../../../../../Tests/PulseTests/Fixtures/muse-subscription.txt");
        let usage = read_body(fixture).unwrap_or_else(|_| panic!("unreadable"));
        assert_eq!(usage.plan.as_deref(), Some("Power"));
        let kinds: Vec<Kind> = usage.windows.iter().map(|w| w.kind).collect();
        assert!(kinds == [Kind::Weekly, Kind::TopUp]);
        let used: Vec<f64> = usage.windows.iter().map(|w| w.used_fraction).collect();
        assert_eq!(used, [0.28, 0.75]);
        assert_eq!(usage.windows[0].window_seconds, 7 * 86_400);
        assert_eq!(
            usage.windows[0].resets_at,
            DateTime::from_timestamp(1_790_596_800, 0)
        );
        assert!(usage.windows[1].resets_at.is_none() && !usage.windows[1].reports_length);
        assert_eq!(usage.cached_balance_text.as_deref(), Some("1B tokens left"));
        assert!(usage.credit_remaining.is_none());
    }

    // MuseTests.rawLabelIsNotABalance, MuseTests.spent
    #[test]
    fn labels_and_clamping() {
        let body = r#"1:{"success":true,"subscription":{"usage":{"percentUsed":28},"topupBalance":250000000,"topupTotal":1000000000,"topupRowValueLabel":"75% used"}}"#;
        let usage = read_body(body).unwrap_or_else(|_| panic!("unreadable"));
        assert_eq!(usage.cached_balance_text.as_deref(), Some("$250.00"));
        assert_eq!(dollars(1_234_567.5), "$1,234,567.50");

        let body = r#"1:{"success":true,"subscription":{"usage":{"percentUsed":140}}}"#;
        let usage = read_body(body).unwrap_or_else(|_| panic!("unreadable"));
        assert_eq!(usage.windows[0].used_fraction, 1.0);
        assert!(usage.windows[0].is_exhausted);
    }

    // MuseTests.unreadable, MuseTests.signedOut
    #[test]
    fn replies_without_figures() {
        for body in [
            r#"1:{"success":false}"#,
            r#"1:{"success":true,"subscription":{"usage":{}}}"#,
            r#"1:{"success":true,"subscription":{"usage":{"percentUsed":"28"}}}"#,
            r#"{"success":true,"subscription":{"usage":{"percentUsed":28}}}"#,
            "not a flight reply",
        ] {
            assert!(matches!(
                read_body(body),
                Err(Unavailability::UnreadableReply)
            ));
        }
        for body in [
            r#"{"prelude":{"user":{"kind":"loggedOut"}}}"#,
            r#"{\"prelude\":{\"user\":{\"kind\":\"loggedOut\"}}}"#,
        ] {
            assert!(matches!(
                read_body(body),
                Err(Unavailability::SessionExpired)
            ));
        }
    }

    // MuseTests.cookie, and an imported session's scope
    #[test]
    fn keeps_the_site_session() {
        assert_eq!(
            cookie_header("hatch_sess=abc; _ga=xyz").as_deref(),
            Some("hatch_sess=abc")
        );
        assert_eq!(
            cookie_header("Cookie: hatch_sess=abc").as_deref(),
            Some("hatch_sess=abc")
        );
        assert_eq!(cookie_header("_ga=xyz"), None);
        assert_eq!(cookie_header(""), None);
        let saved = r#"{"pulseSession":1,"cookies":[{"name":"hatch_sess","value":"abc","domain":"muse.ai","hostOnly":true,"path":"/","secure":true},{"name":"other","value":"x","domain":"auth.muse.ai","hostOnly":true,"path":"/","secure":true}]}"#;
        assert_eq!(cookie_header(saved).as_deref(), Some("hatch_sess=abc"));
    }

    // MuseTests.actionID, MuseTests.chunkPaths, MuseTests.settingsLoader
    #[test]
    fn finds_the_action() {
        let id = "a1".repeat(20);
        let plans = "b2".repeat(20);
        let chunk = format!(
            r#"(0,d.createServerReference)("{plans}",d.callServer,void 0,d.findSourceMapURL,"fetchSubscriptionPlansAction");(0,d.createServerReference)("{id}",d.callServer,void 0,d.findSourceMapURL,"fetchSubscriptionAction")"#
        );
        assert_eq!(action_id(&chunk), Some(id));
        assert_eq!(action_id("no action here"), None);

        let page = r#"<script src="/_next/static/chunks/app.js"></script>
<link href="/_next/static/immutable/chunks/settings-1.js">
<script src="/_next/static/chunks/app.js"></script>
<script src="https://elsewhere.example/static/chunks/other.js"></script>"#;
        assert_eq!(
            chunk_paths(page),
            [
                "/_next/static/chunks/app.js",
                "/_next/static/immutable/chunks/settings-1.js",
                "/_next/static/chunks/other.js",
            ]
        );

        let text = r#"e.A(434304).then(({preloadHatchSettingsData:x})=>x);{434304,s=>{s.v(t=>Promise.all(["static/chunks/settings.js","static/chunks/shared.js"].map(t=>s.l(t))))}}"#;
        assert_eq!(
            settings_loader(text).map(|row| chunk_paths(&row)),
            Some(vec![
                "/_next/static/chunks/settings.js".to_owned(),
                "/_next/static/chunks/shared.js".to_owned(),
            ])
        );
        assert_eq!(settings_loader("nothing here"), None);
    }

    // MuseTests.stale
    #[test]
    fn only_a_stale_action_is_rediscovered() {
        let reply = |status| Response {
            status,
            headers: Default::default(),
            body: Vec::new(),
        };
        for status in [400, 404, 409] {
            assert!(needs_rediscovery(&reply(status)));
        }
        for status in [403, 429, 500] {
            assert!(!needs_rediscovery(&reply(status)));
        }
        let mut redirect = reply(307);
        redirect.headers.insert(
            "location".into(),
            "https://auth.muse.ai/aymh/?origin=x".into(),
        );
        assert!(is_signed_out(&redirect));
    }
}

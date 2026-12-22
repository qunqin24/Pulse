use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use serde_json::Value;

pub struct Codebuff;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Codebuff,
    display_name: "Codebuff",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::ApiKey { optional: true },
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::ApiKey,
        UsageSource::SavedLogin,
    ],
    sites: &[],
    setup_slug: "codebuff",
    discovery_paths: &[".config/manicode"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

fn saved_token_from(data: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(data).ok()?;
    let root = value.as_object()?;
    let profile = root.get("default").and_then(Value::as_object);
    for candidate in [
        profile.and_then(|p| p.get("authToken")),
        root.get("authToken"),
    ] {
        let Some(text) = candidate.and_then(Value::as_str) else {
            continue;
        };
        let token = text.trim_matches(char::is_whitespace);
        if !token.is_empty() {
            return Some(token.to_owned());
        }
    }
    None
}

fn saved_token(ctx: &FetchContext<'_>) -> Option<String> {
    let path = ctx
        .env
        .paths
        .home()
        .join(".config")
        .join("manicode")
        .join("credentials.json");
    let data = ctx.env.files.read(&path)?;
    saved_token_from(&data)
}

#[async_trait]
impl UsageProvider for Codebuff {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        use Unavailability::*;
        let (token, cli_login) = if ctx.source != UsageSource::SavedLogin {
            if let Some(pasted) = ctx.trimmed_credential() {
                (pasted.to_owned(), false)
            } else if ctx.source != UsageSource::ApiKey {
                match saved_token(&ctx) {
                    Some(saved) => (saved, true),
                    None => return ProviderUsage::unavailable(ctx.account.clone(), ApiKeyMissing),
                }
            } else {
                return ProviderUsage::unavailable(ctx.account.clone(), ApiKeyMissing);
            }
        } else {
            match saved_token(&ctx) {
                Some(saved) => (saved, true),
                None => {
                    return ProviderUsage::unavailable(ctx.account.clone(), LocalLoginMissing);
                }
            }
        };
        let mut request = profile_http::bearer("https://www.codebuff.com/api/v1/usage", &token);
        request.method = "POST".into();
        request
            .headers
            .insert("Content-Type".into(), "application/json".into());
        request.body = Some(br#"{"fingerprintId":"pulse-usage"}"#.to_vec());
        let refused = if cli_login {
            LocalLoginExpired
        } else {
            ApiKeyRefused
        };
        let usage = ctx.env.http.send(request);
        let subscription = async {
            if !cli_login {
                return None;
            }
            let request =
                profile_http::bearer("https://www.codebuff.com/api/user/subscription", &token);
            let reply = ctx.env.http.send(request).await.ok()?;
            profile_http::classify(reply, ApiKeyRefused).ok()
        };
        // Start both siblings, in replay order. As with Swift's async let,
        // drop an outstanding subscription immediately on a usage failure.
        tokio::pin!(usage, subscription);
        let mut extra = None;
        let usage_result = std::future::poll_fn(|cx| {
            let reply = usage.as_mut().poll(cx);
            if extra.is_none() {
                if let std::task::Poll::Ready(value) = subscription.as_mut().poll(cx) {
                    extra = Some(value);
                }
            }
            reply
        })
        .await
        .and_then(|reply| profile_http::classify(reply, refused));
        let body = match usage_result {
            Ok(body) => body,
            Err(reason) => return ProviderUsage::unavailable(ctx.account.clone(), reason),
        };
        let subscription = match extra {
            Some(value) => value,
            None => subscription.await,
        };
        match read_reply(&body, subscription.as_deref()) {
            Ok(reading) => {
                let mut usage =
                    ProviderUsage::new(ctx.account.clone(), State::Live, Some(ctx.env.clock.now()));
                usage.windows = reading.windows;
                usage.plan = reading.plan;
                usage.has_balance = reading.has_balance;
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account.clone(), reason),
        }
    }
}

struct Reading {
    windows: Vec<UsageWindow>,
    plan: Option<String>,
    has_balance: bool,
}

fn read_reply(body: &[u8], subscription: Option<&[u8]>) -> Result<Reading, Unavailability> {
    let value: Value = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    let Some(root) = value.as_object() else {
        return Err(Unavailability::UnreadableReply);
    };
    let used = number(root.get("usage")).or_else(|| number(root.get("used")));
    let quota = number(root.get("quota")).or_else(|| number(root.get("limit")));
    let mut windows = vec![];
    if let (Some(used), Some(quota)) = (used, quota) {
        if quota > 0.0 {
            let mut window = UsageWindow::new(
                "codebuff.credits",
                Kind::Credits,
                used / quota,
                30 * 86_400,
                date(root.get("next_quota_reset")),
            );
            window.reports_length = false;
            window.is_exhausted = used >= quota;
            windows.push(window);
        }
    }
    let mut plan = None;
    if let Some(subscription) = subscription {
        if let Ok(value) = serde_json::from_slice::<Value>(subscription) {
            if let Some(reply) = value.as_object() {
                let details = reply.get("subscription").and_then(Value::as_object);
                let limit = reply.get("rateLimit").and_then(Value::as_object);
                let weekly_used = number(limit.and_then(|limit| limit.get("weeklyUsed")))
                    .or_else(|| number(limit.and_then(|limit| limit.get("used"))));
                let weekly_limit = number(limit.and_then(|limit| limit.get("weeklyLimit")))
                    .or_else(|| number(limit.and_then(|limit| limit.get("limit"))));
                if let (Some(weekly_used), Some(weekly_limit)) = (weekly_used, weekly_limit) {
                    if weekly_limit > 0.0 {
                        let mut window = UsageWindow::new(
                            "codebuff.weekly",
                            Kind::Weekly,
                            weekly_used / weekly_limit,
                            7 * 86_400,
                            date(limit.and_then(|limit| limit.get("weeklyResetsAt"))),
                        );
                        window.is_exhausted = weekly_used >= weekly_limit;
                        windows.push(window);
                    }
                }
                let candidates = [
                    details.and_then(|details| details.get("displayName")),
                    reply.get("displayName"),
                    details.and_then(|details| details.get("tier")),
                    reply.get("tier"),
                ];
                plan = candidates
                    .into_iter()
                    .filter_map(|candidate| candidate.and_then(Value::as_str))
                    .map(|text| text.trim_matches([' ', '\t']))
                    .find(|text| !text.is_empty())
                    .map(|text| {
                        let mut chars = text.chars();
                        match chars.next() {
                            Some(first) => {
                                format!("{}{}", first.to_uppercase(), chars.as_str())
                            }
                            None => String::new(),
                        }
                    });
            }
        }
    }
    windows.sort_by_key(|window| window.window_seconds);
    let remaining = number(root.get("remainingBalance")).or_else(|| number(root.get("remaining")));
    if windows.is_empty() && remaining.is_none() {
        return Err(Unavailability::NoLimitsReported);
    }
    Ok(Reading {
        windows,
        plan,
        has_balance: remaining.is_some(),
    })
}

fn number(value: Option<&Value>) -> Option<f64> {
    let figure = match value {
        Some(Value::Number(number)) => number.as_f64()?,
        Some(Value::String(text)) => text.trim_matches([' ', '\t']).parse::<f64>().ok()?,
        _ => return None,
    };
    (figure.is_finite() && figure >= 0.0).then_some(figure)
}

fn date(value: Option<&Value>) -> Option<Instant> {
    match value? {
        Value::String(text) => {
            let trimmed = text.trim_matches([' ', '\t']);
            if let Some(date) = parse_iso(trimmed) {
                return Some(date);
            }
            epoch(text.parse::<f64>().ok()?)
        }
        Value::Number(number) => epoch(number.as_f64()?),
        _ => None,
    }
}

fn parse_iso(text: &str) -> Option<Instant> {
    if text.is_empty() {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&chrono::Utc))
}

fn epoch(value: f64) -> Option<Instant> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let seconds = if value > 10_000_000_000.0 {
        value / 1_000.0
    } else {
        value
    };
    if !seconds.is_finite() || seconds <= 0.0 || seconds > 9_000_000_000_000_000_000.0 {
        return None;
    }
    let whole = seconds.trunc();
    let mut secs = whole as i64;
    let mut nanos = ((seconds - whole) * 1_000_000_000.0).round();
    if nanos >= 1_000_000_000.0 {
        secs = secs.checked_add(1)?;
        nanos -= 1_000_000_000.0;
    }
    if nanos < 0.0 {
        return None;
    }
    chrono::DateTime::from_timestamp(secs, nanos as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A refused CLI request must not wait for the optional subscription.
    #[test]
    fn cli_refusal_cancels_a_slow_subscription() {
        use pulse_platform::{
            Http, Request, Response,
            replay::{MemoryFiles, offline},
        };
        use std::{
            sync::{
                Arc,
                atomic::{AtomicBool, Ordering},
            },
            task::{Context, Waker},
        };

        struct SlowSubscription(AtomicBool);
        #[async_trait]
        impl Http for SlowSubscription {
            async fn send(&self, request: Request) -> Result<Response, Unavailability> {
                if request.method == "GET" {
                    self.0.store(true, Ordering::SeqCst);
                    return std::future::pending().await;
                }
                Ok(Response {
                    status: 401,
                    headers: Default::default(),
                    body: Vec::new(),
                })
            }
        }
        let http = Arc::new(SlowSubscription(AtomicBool::new(false)));
        let mut env = offline("/home/user".into(), Instant::UNIX_EPOCH);
        env.http = http.clone();
        let mut files = MemoryFiles::default();
        files.0.insert(
            env.paths.home().join(".config/manicode/credentials.json"),
            (
                br#"{"authToken":"synthetic"}"#.to_vec(),
                Instant::UNIX_EPOCH,
            ),
        );
        env.files = Arc::new(files);
        let settings = Default::default();
        let mut read = Codebuff.fetch(FetchContext {
            account: pulse_model::AccountKey::primary(ProviderId::Codebuff),
            credential: None,
            server_address: None,
            site: None,
            source: UsageSource::SavedLogin,
            settings: &settings,
            env: &env,
        });
        let mut cx = Context::from_waker(Waker::noop());
        let answer = read.as_mut().poll(&mut cx);
        assert!(http.0.load(Ordering::SeqCst));
        assert!(matches!(
            answer,
            std::task::Poll::Ready(ProviderUsage {
                state: State::Unavailable {
                    reason: Unavailability::LocalLoginExpired
                },
                ..
            })
        ));
    }

    // CodebuffTests.savedToken
    #[test]
    fn saved_tokens() {
        assert_eq!(
            saved_token_from(br#"{"default":{"authToken":" a "}}"#).as_deref(),
            Some("a")
        );
        assert_eq!(
            saved_token_from(br#"{"authToken":"b","fingerprintId":"fp"}"#).as_deref(),
            Some("b")
        );
        assert_eq!(saved_token_from(br#"{"default":{}}"#), None);
        assert_eq!(saved_token_from(b"not json"), None);
    }

    // CodebuffTests.credits
    #[test]
    fn credits_only() {
        let body = include_bytes!("../../../../../Tests/PulseTests/Fixtures/codebuff-usage.json");
        let reading = read_reply(body, None).unwrap();
        assert_eq!(reading.windows.len(), 1);
        assert!(reading.has_balance);
        let credits = &reading.windows[0];
        assert_eq!(credits.kind, Kind::Credits);
        assert_eq!(credits.used_fraction, 0.25);
        assert_eq!(credits.resets_at, parse_iso("2026-05-01T00:00:00Z"));
        assert!(!credits.reports_length);
        assert_eq!(credits.window_seconds, 30 * 86_400);
    }

    // CodebuffTests.strings
    #[test]
    fn strings_and_epoch_seconds() {
        let json =
            br#"{"usage":"12","quota":"100","remainingBalance":"88","next_quota_reset":1777680000}"#;
        let reading = read_reply(json, None).unwrap();
        let credits = &reading.windows[0];
        assert_eq!(credits.used_fraction, 0.12);
        assert_eq!(
            credits.resets_at,
            chrono::DateTime::from_timestamp(1_777_680_000, 0)
        );
    }

    // CodebuffTests.missingQuota
    #[test]
    fn missing_quota() {
        let reading = read_reply(br#"{"usage":25,"remainingBalance":75}"#, None).unwrap();
        assert!(reading.windows.is_empty());
        assert!(reading.has_balance);
    }

    // CodebuffTests.nothing
    #[test]
    fn nothing_reported() {
        for json in [r#"{}"#, r#"{"usage":-1,"quota":-5,"remainingBalance":-2}"#] {
            assert!(matches!(
                read_reply(json.as_bytes(), None),
                Err(Unavailability::NoLimitsReported)
            ));
        }
    }

    // CodebuffTests.unreadable
    #[test]
    fn unreadable() {
        for json in ["not json", "[]"] {
            assert!(
                matches!(
                    read_reply(json.as_bytes(), None),
                    Err(Unavailability::UnreadableReply)
                ),
                "{json}"
            );
        }
    }

    // CodebuffTests.weekly
    #[test]
    fn weekly_and_plan() {
        let usage = include_bytes!("../../../../../Tests/PulseTests/Fixtures/codebuff-usage.json");
        let subscription =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/codebuff-subscription.json");
        let reading = read_reply(usage, Some(subscription)).unwrap();
        assert_eq!(
            reading.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Weekly, Kind::Credits]
        );
        assert_eq!(reading.windows[0].used_fraction, 0.3);
        assert!(reading.windows[0].reports_length);
        assert_eq!(
            reading.windows[0].resets_at,
            parse_iso("2026-05-08T00:00:00Z")
        );
        assert_eq!(reading.plan.as_deref(), Some("Pro"));
    }

    // CodebuffTests.badSubscription
    #[test]
    fn bad_subscription() {
        let usage = include_bytes!("../../../../../Tests/PulseTests/Fixtures/codebuff-usage.json");
        let reading = read_reply(usage, Some(b"oops")).unwrap();
        assert_eq!(
            reading.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Credits]
        );
    }

    #[test]
    fn fallbacks_and_dates() {
        let reading = read_reply(
            br#"{"usage":true,"used":" 3 ","quota":-5,"limit":" 10 ","remainingBalance":-1,"remaining":2,"next_quota_reset":"1777680000"}"#,
            None,
        )
        .unwrap();
        assert_eq!(reading.windows[0].used_fraction, 0.3);
        assert_eq!(
            reading.windows[0].resets_at,
            chrono::DateTime::from_timestamp(1_777_680_000, 0)
        );
        assert!(reading.has_balance);
        let ms = read_reply(
            br#"{"usage":1,"quota":2,"remainingBalance":0,"next_quota_reset":1777680000000}"#,
            None,
        )
        .unwrap();
        assert_eq!(
            ms.windows[0].resets_at,
            chrono::DateTime::from_timestamp(1_777_680_000, 0)
        );
        let exhausted =
            read_reply(br#"{"usage":2,"quota":2,"next_quota_reset":false}"#, None).unwrap();
        assert!(exhausted.windows[0].is_exhausted);
        assert_eq!(exhausted.windows[0].resets_at, None);
    }
}

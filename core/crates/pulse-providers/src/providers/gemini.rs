use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::{Request, Response};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub struct Gemini;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Gemini,
    display_name: "Gemini CLI",
    billing: Billing::Subscription,
    icon_resource: "geminicli",
    credential: Credential::LocalLogin,
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "gemini",
    discovery_paths: &[".gemini"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const LOAD_CODE_ASSIST: &str = "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist";
const RETRIEVE_USER_QUOTA: &str =
    "https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota";

fn is_swift_whitespace(c: char) -> bool {
    c.is_whitespace()
        && !matches!(
            c,
            '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
}

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|s| !s.is_empty())?;
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(n) => n.as_f64(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn json_object(data: &[u8]) -> Option<serde_json::Map<String, Value>> {
    match serde_json::from_slice::<Value>(data).ok()? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

fn says_unsupported(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains("unsupported_client") || text.contains("ineligibletiererror")
}

fn uses_google_login(settings: &[u8]) -> bool {
    let Some(json) = json_object(settings) else {
        return true;
    };
    let nested = json
        .get("security")
        .and_then(Value::as_object)
        .and_then(|security| security.get("auth"))
        .and_then(Value::as_object)
        .and_then(|auth| auth.get("selectedType"))
        .and_then(Value::as_str);
    let selected = nested.or_else(|| json.get("selectedAuthType").and_then(Value::as_str));
    !matches!(selected, Some("gemini-api-key" | "api-key" | "vertex-ai"))
}

fn access_token(data: &[u8], now: Instant) -> Result<String, Unavailability> {
    let Some(json) = json_object(data) else {
        return Err(Unavailability::LocalLoginMissing);
    };
    let Some(token) = json
        .get("access_token")
        .and_then(Value::as_str)
        .map(|token| token.trim_matches(char::is_whitespace))
        .filter(|token| !token.is_empty())
    else {
        return Err(Unavailability::LocalLoginExpired);
    };
    if let Some(milliseconds) = number(json.get("expiry_date")) {
        let now_seconds =
            now.timestamp() as f64 + f64::from(now.timestamp_subsec_nanos()) / 1_000_000_000.0;
        if milliseconds / 1000.0 <= now_seconds {
            return Err(Unavailability::LocalLoginExpired);
        }
    }
    Ok(token.to_owned())
}

#[derive(Default)]
struct CodeAssist {
    project: Option<String>,
    plan: Option<String>,
    unsupported_client: bool,
}

fn code_assist(data: &[u8]) -> CodeAssist {
    let Some(json) = json_object(data) else {
        return CodeAssist::default();
    };
    let companion = json.get("cloudaicompanionProject");
    let raw_project = companion.and_then(Value::as_str).or_else(|| {
        let object = companion.and_then(Value::as_object)?;
        object
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| object.get("projectId").and_then(Value::as_str))
    });
    let project = raw_project
        .map(|text| text.trim_matches(char::is_whitespace).to_owned())
        .filter(|text| !text.is_empty());

    let paid = json
        .get("paidTier")
        .and_then(Value::as_object)
        .and_then(|tier| tier.get("name"))
        .and_then(Value::as_str);
    let current = json
        .get("currentTier")
        .and_then(Value::as_object)
        .and_then(|tier| tier.get("name"))
        .and_then(Value::as_str);
    let plan = [paid, current]
        .into_iter()
        .flatten()
        .map(|name| name.trim_matches(char::is_whitespace).to_owned())
        .find(|name| !name.is_empty());

    let ineligible: &[Value] = match json.get("ineligibleTiers") {
        Some(Value::Array(items)) if items.iter().all(Value::is_object) => items,
        _ => &[],
    };
    let unsupported = paid.is_none()
        && !json.contains_key("currentTier")
        && ineligible.iter().any(|tier| {
            let Some(object) = tier.as_object() else {
                return false;
            };
            ["reasonCode", "reasonMessage"].iter().any(|key| {
                object
                    .get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(says_unsupported)
            })
        });

    CodeAssist {
        project,
        plan,
        unsupported_client: unsupported,
    }
}

fn quota(reply: Response, unsupported_client: bool) -> Result<Vec<u8>, Unavailability> {
    if reply.status == 403 {
        let body = String::from_utf8_lossy(&reply.body);
        if unsupported_client || says_unsupported(&body) {
            return Err(Unavailability::NoPlan);
        }
    }
    profile_http::classify(reply, Unavailability::LocalLoginExpired)
}

#[derive(Deserialize)]
struct QuotaReply {
    #[serde(default)]
    buckets: Option<Vec<Bucket>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bucket {
    #[serde(default)]
    model_id: Option<String>,
    #[serde(default)]
    remaining_fraction: Option<f64>,
    #[serde(default)]
    reset_time: Option<String>,
}

fn reading(data: &[u8], account: AccountKey, plan: Option<String>, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<QuotaReply>(data) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(buckets) = reply.buckets else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };

    let mut least: BTreeMap<String, (f64, Option<String>)> = BTreeMap::new();
    for bucket in buckets {
        let Some(model) = bucket
            .model_id
            .map(|model| model.trim_matches(is_swift_whitespace).to_owned())
            .filter(|model| !model.is_empty())
        else {
            continue;
        };
        let Some(remaining) = bucket
            .remaining_fraction
            .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
        else {
            continue;
        };
        if let Some((known, _)) = least.get(&model) {
            if *known <= remaining {
                continue;
            }
        }
        least.insert(model, (remaining, bucket.reset_time));
    }

    let windows: Vec<UsageWindow> = least
        .into_iter()
        .map(|(model, (remaining, reset))| {
            let mut window = UsageWindow::new(
                format!("gemini.{model}"),
                Kind::Daily,
                1.0 - remaining,
                86_400,
                parse_date(reset.as_deref()),
            );
            window.scope = Some(model);
            window.reports_length = false;
            window.is_exhausted = remaining <= 0.0;
            window
        })
        .collect();

    if windows.is_empty() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    usage
}

fn post(url: &str, token: &str, body: Vec<u8>) -> Request {
    let mut request = profile_http::bearer(url, token);
    request.method = "POST".into();
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    request.body = Some(body);
    request
}

fn home_path(ctx: &FetchContext<'_>, name: &str) -> std::path::PathBuf {
    // `GEMINI_CLI_HOME` names the folder that holds `.gemini`.
    let paths = ctx.env.paths.as_ref();
    let holder = paths.config("gemini").unwrap_or_else(|| paths.home());
    holder.join(".gemini").join(name)
}

#[async_trait]
impl UsageProvider for Gemini {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let settings = home_path(&ctx, "settings.json");
        if let Some(data) = ctx.env.files.read(&settings) {
            if !uses_google_login(&data) {
                return ProviderUsage::unavailable(ctx.account, Unavailability::LocalLoginMissing);
            }
        }
        let Some(saved) = ctx.env.files.read(&home_path(&ctx, "oauth_creds.json")) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::LocalLoginMissing);
        };
        let now = ctx.env.clock.now();
        let token = match access_token(&saved, now) {
            Ok(token) => token,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };

        let mut assist = CodeAssist::default();
        let body = serde_json::json!({
            "metadata": {"ideType": "GEMINI_CLI", "pluginType": "GEMINI"}
        })
        .to_string()
        .into_bytes();
        if let Ok(reply) = ctx
            .env
            .http
            .send(post(LOAD_CODE_ASSIST, &token, body))
            .await
        {
            if reply.status == 401 {
                return ProviderUsage::unavailable(ctx.account, Unavailability::LocalLoginExpired);
            } else if !(200..300).contains(&reply.status) {
                let text = String::from_utf8_lossy(&reply.body);
                if says_unsupported(&text) {
                    return ProviderUsage::unavailable(ctx.account, Unavailability::NoPlan);
                }
            } else {
                assist = code_assist(&reply.body);
            }
        }

        let quota_body = match &assist.project {
            Some(project) => serde_json::json!({"project": project}),
            None => serde_json::json!({}),
        }
        .to_string()
        .into_bytes();
        let reply = match ctx
            .env
            .http
            .send(post(RETRIEVE_USER_QUOTA, &token, quota_body))
            .await
        {
            Ok(reply) => reply,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        match quota(reply, assist.unsupported_client) {
            Ok(data) => reading(&data, ctx.account, assist.plan, now),
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUOTA: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/gemini-retrieve-user-quota.json");
    const ASSIST: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/gemini-load-code-assist.json");
    const UNSUPPORTED: &str = include_str!(
        "../../../../../Tests/PulseTests/Fixtures/gemini-load-code-assist-unsupported.json"
    );

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::Gemini)
    }

    fn now() -> Instant {
        DateTime::parse_from_rfc3339("2026-07-16T00:00:00.000Z")
            .expect("timestamp")
            .to_utc()
    }

    // GeminiTests.models
    #[test]
    fn models() {
        let usage = reading(
            QUOTA.as_bytes(),
            account(),
            Some("Gemini Code Assist Standard".into()),
            now(),
        );
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == account());
        assert_eq!(usage.plan.as_deref(), Some("Gemini Code Assist Standard"));
        let scopes: Vec<_> = usage.windows.iter().map(|w| w.scope.clone()).collect();
        assert_eq!(
            scopes,
            vec![
                Some("gemini-2.5-flash".into()),
                Some("gemini-2.5-flash-lite".into()),
                Some("gemini-2.5-pro".into())
            ]
        );
        let fractions: Vec<_> = usage.windows.iter().map(|w| w.used_fraction).collect();
        assert_eq!(fractions, vec![0.125, 1.0, 0.5]);
        let exhausted: Vec<_> = usage.windows.iter().map(|w| w.is_exhausted).collect();
        assert_eq!(exhausted, vec![false, true, false]);
        assert_eq!(
            usage.windows.get(2).and_then(|w| w.resets_at),
            parse_date(Some("2026-07-17T01:00:00Z"))
        );
        assert_eq!(
            usage.windows.get(1).and_then(|w| w.resets_at),
            parse_date(Some("2026-07-17T00:00:00Z"))
        );
    }

    // GeminiTests.lengthNotClaimed
    #[test]
    fn length_not_claimed() {
        let usage = reading(QUOTA.as_bytes(), account(), None, now());
        assert!(
            usage
                .windows
                .iter()
                .all(|w| w.kind == Kind::Daily && !w.reports_length)
        );
    }

    // GeminiTests.strayBuckets
    #[test]
    fn stray_buckets() {
        let usage = reading(QUOTA.as_bytes(), account(), None, now());
        assert!(
            !usage
                .windows
                .iter()
                .any(|w| w.scope.as_deref() == Some("gemini-2.0-flash"))
        );
        assert_eq!(usage.windows.len(), 3);

        let none = br#"{"buckets":[{"modelId":"gemini-2.5-pro","remainingFraction":1.4},{"remainingFraction":0.2}]}"#;
        assert_eq!(
            reading(none, account(), None, now()).state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
        let empty = br#"{"buckets":[]}"#;
        assert_eq!(
            reading(empty, account(), None, now()).state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // GeminiTests.unreadable
    #[test]
    fn unreadable() {
        for json in [r#"{"error":"nope"}"#, "[]", "not json"] {
            assert_eq!(
                reading(json.as_bytes(), account(), None, now()).state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // GeminiTests.codeAssist
    #[test]
    fn code_assist_parses_project_and_plan() {
        let parsed = code_assist(ASSIST.as_bytes());
        assert_eq!(parsed.project.as_deref(), Some("cloudaicompanion-123"));
        assert_eq!(
            parsed.plan.as_deref(),
            Some("Gemini Code Assist in Google One AI Pro")
        );
        assert!(!parsed.unsupported_client);

        let bare = br#"{"currentTier":{"id":"free-tier","name":"Gemini Code Assist for individuals"},"cloudaicompanionProject":"  "}"#;
        let parsed = code_assist(bare);
        assert_eq!(parsed.project, None);
        assert_eq!(
            parsed.plan.as_deref(),
            Some("Gemini Code Assist for individuals")
        );
    }

    // GeminiTests.unsupportedClient
    #[test]
    fn unsupported_client() {
        let parsed = code_assist(UNSUPPORTED.as_bytes());
        assert!(parsed.unsupported_client);
        assert_eq!(parsed.plan, None);

        let refused = || Response {
            status: 403,
            headers: Default::default(),
            body: br#"{"error":{"status":"PERMISSION_DENIED"}}"#.to_vec(),
        };
        assert_eq!(quota(refused(), true), Err(Unavailability::NoPlan));
        assert_eq!(
            quota(refused(), false),
            Err(Unavailability::LocalLoginExpired)
        );
        let said = Response {
            status: 403,
            headers: Default::default(),
            body: br#"{"error":{"message":"IneligibleTierError"}}"#.to_vec(),
        };
        assert_eq!(quota(said, false), Err(Unavailability::NoPlan));
    }

    // GeminiTests.statuses
    #[test]
    fn statuses() {
        for (status, reason) in [
            (401, Unavailability::LocalLoginExpired),
            (429, Unavailability::RateLimited),
            (500, Unavailability::ServerError),
        ] {
            let reply = Response {
                status,
                headers: Default::default(),
                body: vec![],
            };
            assert_eq!(quota(reply, false), Err(reason));
        }
    }

    // GeminiTests.savedLogin
    #[test]
    fn saved_login() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).expect("timestamp");
        let later = 1_800_000_000_000_i64 + 60_000;
        let earlier = 1_800_000_000_000_i64 - 60_000;
        let ok = format!(r#"{{"access_token":"ya29.token","expiry_date":{later}}}"#);
        assert_eq!(access_token(ok.as_bytes(), now), Ok("ya29.token".into()));
        let expired = format!(r#"{{"access_token":"ya29.token","expiry_date":{earlier}}}"#);
        assert_eq!(
            access_token(expired.as_bytes(), now),
            Err(Unavailability::LocalLoginExpired)
        );
        assert_eq!(
            access_token(br#"{"refresh_token":"1//r"}"#, now),
            Err(Unavailability::LocalLoginExpired)
        );
        assert_eq!(
            access_token(b"not json", now),
            Err(Unavailability::LocalLoginMissing)
        );
    }

    // GeminiTests.authType
    #[test]
    fn auth_type() {
        for (settings, google) in [
            (
                r#"{"security":{"auth":{"selectedType":"gemini-api-key"}}}"#,
                false,
            ),
            (
                r#"{"security":{"auth":{"selectedType":"vertex-ai"}}}"#,
                false,
            ),
            (r#"{"selectedAuthType":"gemini-api-key"}"#, false),
            (
                r#"{"security":{"auth":{"selectedType":"oauth-personal"}}}"#,
                true,
            ),
            (r#"{"theme":"dark"}"#, true),
        ] {
            assert_eq!(uses_google_login(settings.as_bytes()), google);
        }
    }
}

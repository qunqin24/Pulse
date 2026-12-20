use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, Expiry, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;

pub struct Warp;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Warp,
    display_name: "Warp",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "warp",
    discovery_paths: &["/Applications/Warp.app", ".warp"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://app.warp.dev/graphql/v2?op=GetRequestLimitInfo";
const QUERY: &str = "query GetRequestLimitInfo($requestContext: RequestContext!) {\n  user(requestContext: $requestContext) {\n    __typename\n    ... on UserOutput {\n      user {\n        requestLimitInfo { isUnlimited nextRefreshTime requestLimit requestsUsedSinceLastRefresh }\n        bonusGrants { requestCreditsGranted requestCreditsRemaining expiration }\n        workspaces { bonusGrantsInfo { grants { requestCreditsGranted requestCreditsRemaining expiration } } }\n      }\n    }\n  }\n}";

// The macOS version in Warp's client headers and body is the host's
// ProcessInfo version on Swift. Env has no host-version capability yet; the
// port is parked on this constant until the platform supplies one.
const HOST_OS_VERSION: &str = "0.0.0";

#[derive(Deserialize)]
struct Reply {
    data: Option<Payload>,
    errors: Option<Vec<Failure>>,
}

#[derive(Deserialize)]
struct Payload {
    user: Option<Output>,
}

#[derive(Deserialize)]
struct Output {
    user: Option<Account>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    request_limit_info: Option<Limit>,
    bonus_grants: Option<Vec<Grant>>,
    workspaces: Option<Vec<Workspace>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limit {
    is_unlimited: Option<bool>,
    next_refresh_time: Option<String>,
    request_limit: Option<f64>,
    requests_used_since_last_refresh: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Grant {
    request_credits_granted: Option<f64>,
    request_credits_remaining: Option<f64>,
    expiration: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Workspace {
    bonus_grants_info: Option<Info>,
}

#[derive(Deserialize)]
struct Info {
    grants: Option<Vec<Grant>>,
}

#[derive(Deserialize)]
struct Failure {
    #[allow(dead_code)]
    message: Option<String>,
}

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|s| !s.is_empty())?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.to_utc())
}

fn request(key: &str, os_version: &str) -> Request {
    let mut request = profile_http::bearer(ENDPOINT, key);
    request.method = "POST".into();
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    request
        .headers
        .insert("x-warp-client-id".into(), "warp-app".into());
    request
        .headers
        .insert("x-warp-os-category".into(), "macOS".into());
    request
        .headers
        .insert("x-warp-os-name".into(), "macOS".into());
    request
        .headers
        .insert("x-warp-os-version".into(), os_version.into());
    request
        .headers
        .insert("User-Agent".into(), "Warp/1.0".into());
    let body = serde_json::json!({
        "operationName": "GetRequestLimitInfo",
        "query": QUERY,
        "variables": {
            "requestContext": {
                "clientContext": {},
                "osContext": {
                    "category": "macOS",
                    "name": "macOS",
                    "version": os_version,
                },
            },
        },
    });
    request.body = Some(serde_json::to_vec(&body).unwrap_or_default());
    request
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(body) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    if reply
        .errors
        .as_ref()
        .is_some_and(|errors| !errors.is_empty())
    {
        return ProviderUsage::unavailable(account, Unavailability::ServerError);
    }
    let Some(account_data) = reply
        .data
        .as_ref()
        .and_then(|payload| payload.user.as_ref())
        .and_then(|output| output.user.as_ref())
    else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(limit) = account_data.request_limit_info.as_ref() else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let mut windows = Vec::new();
    if limit.is_unlimited != Some(true) {
        if let (Some(cap), Some(used)) = (
            limit
                .request_limit
                .filter(|value| value.is_finite() && *value > 0.0),
            limit
                .requests_used_since_last_refresh
                .filter(|value| value.is_finite() && *value >= 0.0),
        ) {
            let mut window = UsageWindow::new(
                "warp.credits",
                Kind::Credits,
                used / cap,
                30 * 86_400,
                parse_date(limit.next_refresh_time.as_deref()),
            );
            window.reports_length = false;
            window.is_exhausted = used >= cap;
            windows.push(window);
        }
    }
    let mut raw_grants: Vec<&Grant> = Vec::new();
    if let Some(grants) = &account_data.bonus_grants {
        raw_grants.extend(grants.iter());
    }
    if let Some(workspaces) = &account_data.workspaces {
        for workspace in workspaces {
            if let Some(info) = &workspace.bonus_grants_info {
                if let Some(grants) = &info.grants {
                    raw_grants.extend(grants.iter());
                }
            }
        }
    }
    let mut grants: Vec<(f64, f64, Option<Instant>)> = Vec::new();
    for grant in raw_grants {
        let Some(granted) = grant
            .request_credits_granted
            .filter(|value| value.is_finite() && *value > 0.0)
        else {
            continue;
        };
        let Some(left) = grant
            .request_credits_remaining
            .filter(|value| value.is_finite() && *value >= 0.0)
        else {
            continue;
        };
        let expires = parse_date(grant.expiration.as_deref());
        grants.push((granted, left, expires));
    }
    let granted = grants.iter().fold(0.0, |sum, grant| sum + grant.0);
    if granted > 0.0 {
        let left = grants.iter().fold(0.0, |sum, grant| sum + grant.1);
        let mut pack = UsageWindow::new(
            "warp.addon",
            Kind::TopUp,
            (granted - left).max(0.0) / granted,
            30 * 86_400,
            None,
        );
        pack.reports_length = false;
        pack.is_exhausted = left <= 0.0;
        let parts: Vec<(f64, Instant)> = grants
            .iter()
            .filter_map(|grant| grant.2.map(|at| (grant.1, at)))
            .collect();
        pack.next_expiry = Expiry::soonest(&parts, now, |at| at.date_naive());
        windows.push(pack);
    }
    if windows.is_empty() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage
}

#[async_trait]
impl UsageProvider for Warp {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let result = ctx
            .env
            .http
            .send(request(key, HOST_OS_VERSION))
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused));
        match result {
            Ok(body) => reading(&body, ctx.account, ctx.env.clock.now()),
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> AccountKey {
        AccountKey::primary(ProviderId::Warp)
    }

    fn now() -> Instant {
        parse_date(Some("2026-09-25T00:00:00Z")).unwrap_or_default()
    }

    // WarpTests.credits
    #[test]
    fn credits() {
        let body =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/warp-request-limit.json");
        let usage = reading(body, key(), now());
        assert_eq!(usage.state, State::Live);
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Credits, Kind::TopUp]
        );
        let plan = &usage.windows[0];
        assert_eq!(plan.used_fraction, 0.25);
        assert_eq!(plan.resets_at, parse_date(Some("2026-10-01T00:00:00Z")));
        assert!(!plan.reports_length);
        let add_on = &usage.windows[1];
        assert_eq!(add_on.used_fraction, 600.0 / 1_500.0);
        assert_eq!(add_on.resets_at, None);
        let expiry = add_on.next_expiry.as_ref();
        assert_eq!(expiry.map(|e| e.amount), Some(400.0));
        assert_eq!(
            expiry.map(|e| e.at),
            parse_date(Some("2026-10-15T12:00:00Z"))
        );
    }

    // WarpTests.unlimited
    #[test]
    fn unlimited() {
        let body = br#"{"data":{"user":{"__typename":"UserOutput","user":{"requestLimitInfo":{"isUnlimited":true,"requestLimit":0,"requestsUsedSinceLastRefresh":12}}}}}"#;
        assert_eq!(
            reading(body, key(), now()).state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // WarpTests.noFigures
    #[test]
    fn no_figures() {
        for body in [
            &br#"{"data":{"user":{"user":{"requestLimitInfo":{"isUnlimited":false,"requestLimit":0,"requestsUsedSinceLastRefresh":0}}}}}"#[..],
            &br#"{"data":{"user":{"user":{"requestLimitInfo":{"requestLimit":100,"requestsUsedSinceLastRefresh":-1},"bonusGrants":[{"requestCreditsGranted":100,"requestCreditsRemaining":-5}]}}}}"#[..],
            &br#"{"data":{"user":{"user":{"requestLimitInfo":{"requestLimit":100}}}}}"#[..],
        ] {
            assert_eq!(
                reading(body, key(), now()).state,
                State::Unavailable {
                    reason: Unavailability::NoLimitsReported
                }
            );
        }
    }

    // WarpTests.unreadable
    #[test]
    fn unreadable() {
        for body in [
            &b"not json"[..],
            &b"{}"[..],
            &br#"{"data":{"user":{"__typename":"UserFacingError"}}}"#[..],
        ] {
            assert_eq!(
                reading(body, key(), now()).state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // WarpTests.graphQLErrors
    #[test]
    fn graphql_errors() {
        let body = br#"{"errors":[{"message":"Something went wrong"}],"data":null}"#;
        assert_eq!(
            reading(body, key(), now()).state,
            State::Unavailable {
                reason: Unavailability::ServerError
            }
        );
    }

    // WarpTests.request
    #[test]
    fn request_shape() {
        let request = request("wk-key", "26.0.0");
        assert_eq!(request.method, "POST");
        assert_eq!(request.header("Authorization"), Some("Bearer wk-key"));
        assert_eq!(request.header("User-Agent"), Some("Warp/1.0"));
        assert_eq!(request.header("x-warp-client-id"), Some("warp-app"));
        assert_eq!(request.header("x-warp-os-version"), Some("26.0.0"));
        let body = request.body.as_deref().unwrap_or_default();
        let object: serde_json::Value =
            serde_json::from_slice(body).unwrap_or(serde_json::Value::Null);
        assert_eq!(
            object
                .get("operationName")
                .and_then(serde_json::Value::as_str),
            Some("GetRequestLimitInfo")
        );
        assert!(
            object
                .get("query")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|query| query.starts_with("query "))
        );
        assert_eq!(
            object
                .pointer("/variables/requestContext/osContext/version")
                .and_then(serde_json::Value::as_str),
            Some("26.0.0")
        );
    }
}

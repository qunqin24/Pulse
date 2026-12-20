use crate::{
    Billing, Credential as ProviderCredential, FetchContext, ProviderMeta, UsageProvider,
    profile_http,
};
use async_trait::async_trait;
use chrono::Utc;
use pulse_model::{
    Attempt, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageRoute,
    UsageScope, UsageSource, UsageWindow,
};
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

pub struct Devin;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Devin,
    display_name: "Devin",
    billing: Billing::Subscription,
    icon_resource: "devin",
    credential: ProviderCredential::BrowserStorage {
        origin: "https://app.devin.ai",
        keys: &[
            "auth1_session",
            "last-internal-org-for-external-org-v1-*",
            "devin_auth1_token",
            "devin_primary_org_id",
        ],
    },
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::Endpoint,
        UsageSource::Tooling,
    ],
    sites: &[],
    setup_slug: "devin",
    discovery_paths: &[
        "Library/Application Support/Devin/User/globalStorage/state.vscdb",
        "Library/Application Support/Windsurf/User/globalStorage/state.vscdb",
    ],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

/// A pasted bearer token and, beside it, the organization its quota path is
/// scoped by. The app-cache route is not part of this phase.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Credential {
    token: String,
    organization: Option<String>,
}

fn is_internal_id(value: &str) -> bool {
    value.starts_with("org_") || value.starts_with("org-")
}

/// Reduces a slug, `org_…` id or `app.devin.ai` URL to the API's path segment.
fn normalize(raw: &str) -> Option<String> {
    let mut value = raw.trim_matches(char::is_whitespace).to_owned();
    if value.is_empty() {
        return None;
    }

    if let Ok(url) = Url::parse(&value) {
        if let Some(host) = url.host_str() {
            let host = host.to_ascii_lowercase();
            if host == "devin.ai" || host.ends_with(".devin.ai") {
                let segments: Vec<&str> = url
                    .path()
                    .split('/')
                    .filter(|segment| !segment.is_empty())
                    .collect();
                if let (Some(first), Some(second)) = (segments.first(), segments.get(1)) {
                    if *first == "org" || *first == "organizations" {
                        value = format!("{first}/{second}");
                    }
                }
            }
        }
    }

    value = value.trim_matches('/').to_owned();
    if value.is_empty() {
        return None;
    }
    if value.starts_with("org/") || value.starts_with("organizations/") {
        return Some(value);
    }
    Some(if is_internal_id(&value) {
        format!("organizations/{value}")
    } else {
        format!("org/{value}")
    })
}

impl Credential {
    fn pasted(pasted: Option<&str>) -> Option<Self> {
        let mut text = pasted
            .unwrap_or("")
            .trim_matches(char::is_whitespace)
            .to_owned();
        if text.is_empty() {
            return None;
        }

        if let Some(colon) = text.find(':') {
            if text[..colon].to_lowercase() == "authorization" {
                text = text[colon + 1..]
                    .trim_matches(char::is_whitespace)
                    .to_owned();
            }
        }
        if text.to_lowercase().starts_with("bearer ") {
            text = text
                .chars()
                .skip(7)
                .collect::<String>()
                .trim_matches(char::is_whitespace)
                .to_owned();
        }

        let parts: Vec<&str> = text.split_whitespace().collect();
        let token = (*parts.first()?).to_owned();
        if token.is_empty() {
            return None;
        }
        let organization = parts.get(1).and_then(|raw| normalize(raw));
        Some(Self {
            token,
            organization,
        })
    }

    fn internal_id(&self) -> Option<String> {
        self.organization
            .as_deref()
            .and_then(|organization| organization.strip_prefix("organizations/"))
            .map(str::to_owned)
    }

    fn paths(&self) -> Vec<String> {
        let Some(organization) = &self.organization else {
            return vec![];
        };
        let mut paths = vec![organization.clone()];
        if let Some(internal_id) = self.internal_id() {
            paths.insert(0, internal_id);
        }
        if let Some(slug) = organization.strip_prefix("org/") {
            paths.push(slug.to_owned());
            if is_internal_id(slug) {
                paths.push(format!("organizations/{slug}"));
            }
        }
        let mut seen = HashSet::new();
        paths.retain(|path| seen.insert(path.clone()));
        paths
            .into_iter()
            .map(|path| format!("{path}/billing/quota/usage"))
            .collect()
    }

    fn endpoint_scope(&self) -> UsageScope {
        UsageScope {
            route: UsageRoute::Endpoint,
            organization: self.organization.clone(),
            identity: Some(profile_http::fingerprint(&self.token)),
        }
    }
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64().filter(|n| n.is_finite()),
        _ => None,
    }
}

fn epoch(number: f64) -> Option<Instant> {
    if !number.is_finite() || number <= 0. {
        return None;
    }
    let seconds = if number > 10_000_000_000. {
        number / 1000.
    } else {
        number
    };
    if !(1e-9..=8.2e12).contains(&seconds) {
        return None;
    }
    let mut whole = seconds.trunc() as i64;
    let mut nanos = ((seconds - seconds.trunc()) * 1_000_000_000.).round() as u32;
    if nanos >= 1_000_000_000 {
        whole = whole.checked_add(1)?;
        nanos = 0;
    }
    chrono::DateTime::from_timestamp(whole, nanos)
}

/// Default `ISO8601DateFormatter` options: no fractional seconds.
fn parse_iso8601(text: &str) -> Option<Instant> {
    if text.contains('.') {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn date(value: Option<&Value>) -> Option<Instant> {
    match value? {
        Value::String(text) => {
            if let Some(date) = parse_iso8601(text) {
                return Some(date);
            }
            text.parse::<f64>().ok().and_then(epoch)
        }
        other => number(Some(other)).and_then(epoch),
    }
}

/// The live endpoint's reply: percentages are what was used, snake case.
#[derive(Debug, PartialEq)]
struct Reply {
    plan_name: Option<String>,
    daily_used_percent: Option<f64>,
    weekly_used_percent: Option<f64>,
    daily_reset_at: Option<Instant>,
    weekly_reset_at: Option<Instant>,
    hide_daily_quota: bool,
    hide_weekly_quota: bool,
    overage_balance: Option<f64>,
    has_quota_allocation: bool,
}

impl Reply {
    fn parse(body: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(body).ok()?;
        let object = value.as_object()?;

        let plan_name = ["plan_name", "planName", "plan", "tier"]
            .into_iter()
            .find_map(|key| object.get(key).and_then(Value::as_str))
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        let daily_used_percent = number(object.get("daily_percentage"));
        let weekly_used_percent = number(object.get("weekly_percentage"));
        let daily_reset_at = date(object.get("daily_reset_at"));
        let weekly_reset_at = date(object.get("weekly_reset_at"));
        let hide_daily_quota = object
            .get("hide_daily_quota")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let hide_weekly_quota = object
            .get("hide_weekly_quota")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let has_quota_allocation = object
            .get("has_quota_allocation")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let overage_balance = number(object.get("overage_balance"))
            .or_else(|| number(object.get("overage_balance_cents")).map(|cents| cents / 100.));

        if daily_used_percent.is_none()
            && weekly_used_percent.is_none()
            && overage_balance.is_none()
        {
            return None;
        }
        Some(Self {
            plan_name,
            daily_used_percent,
            weekly_used_percent,
            daily_reset_at,
            weekly_reset_at,
            hide_daily_quota,
            hide_weekly_quota,
            overage_balance,
            has_quota_allocation,
        })
    }

    fn windows(&self) -> Vec<UsageWindow> {
        if !self.has_quota_allocation {
            return vec![];
        }
        let mut windows = vec![];
        if !self.hide_daily_quota {
            if let Some(used) = self.daily_used_percent {
                windows.push(UsageWindow::new(
                    "devin-daily",
                    Kind::Daily,
                    (used / 100.).clamp(0., 1.),
                    86_400,
                    self.daily_reset_at,
                ));
            }
        }
        if !self.hide_weekly_quota {
            if let Some(used) = self.weekly_used_percent {
                windows.push(UsageWindow::new(
                    "devin-weekly",
                    Kind::Weekly,
                    (used / 100.).clamp(0., 1.),
                    604_800,
                    self.weekly_reset_at,
                ));
            }
        }
        windows
    }
}

enum Fetch {
    Reply(Vec<u8>),
    Failed(Unavailability),
}

async fn get(ctx: &FetchContext<'_>, path: &str, credential: &Credential) -> Fetch {
    let mut request = pulse_platform::Request::get(format!("https://app.devin.ai/api/{path}"));
    request.headers.insert(
        "Authorization".into(),
        format!("Bearer {}", credential.token),
    );
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    if let Some(internal_id) = credential.internal_id() {
        request.headers.insert("x-cog-org-id".into(), internal_id);
    }
    let reply = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(_) => return Fetch::Failed(Unavailability::Unreachable),
    };
    match reply.status {
        200 => Fetch::Reply(reply.body),
        401 | 403 => Fetch::Failed(Unavailability::ApiKeyRefused),
        429 => Fetch::Failed(Unavailability::RateLimited),
        _ => Fetch::Failed(Unavailability::ServerError),
    }
}

async fn live(ctx: &FetchContext<'_>, credential: &Credential) -> ProviderUsage {
    let paths = credential.paths();
    if paths.is_empty() {
        return ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::DevinOrganizationMissing,
        );
    }
    let mut last_reason = Unavailability::Unreachable;
    for path in paths {
        match get(ctx, &path, credential).await {
            Fetch::Reply(data) => {
                let Some(reply) = Reply::parse(&data) else {
                    return ProviderUsage::unavailable(
                        ctx.account.clone(),
                        Unavailability::UnreadableReply,
                    );
                };
                let windows = reply.windows();
                if windows.is_empty() && reply.overage_balance.is_none() {
                    return ProviderUsage::unavailable(
                        ctx.account.clone(),
                        Unavailability::NoLimitsReported,
                    );
                }
                let now = ctx.env.clock.now();
                let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(now));
                usage.windows = windows;
                usage.plan = reply.plan_name;
                if reply.overage_balance.is_some() {
                    usage.has_balance = true;
                }
                return usage;
            }
            Fetch::Failed(reason) => {
                if reason != Unavailability::ServerError {
                    return ProviderUsage::unavailable(ctx.account.clone(), reason);
                }
                last_reason = reason;
            }
        }
    }
    ProviderUsage::unavailable(ctx.account.clone(), last_reason)
}

fn record_endpoint(usage: &mut ProviderUsage) {
    usage.origin = usage.reports_something().then_some(UsageRoute::Endpoint);
    usage.attempts = vec![Attempt {
        route: UsageRoute::Endpoint,
        state: usage.state,
        discarded_for_account_mismatch: false,
    }];
}

#[async_trait]
impl UsageProvider for Devin {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        // Phase 1 ports only the pasted token and organization endpoint route.
        // The saved-plan app-cache route is left for phase 2.
        if ctx.source == UsageSource::Tooling {
            return ProviderUsage::unavailable(ctx.account, Unavailability::DevinAppMissing);
        }
        let Some(credential) = Credential::pasted(ctx.credential.as_deref()) else {
            let mut usage = ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
            record_endpoint(&mut usage);
            return usage;
        };
        let mut usage = live(&ctx, &credential).await;
        usage.source_scope = Some(credential.endpoint_scope());
        record_endpoint(&mut usage);
        usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // DevinParsingTests.credentialAcceptsWhatPeopleActuallyCopy
    #[test]
    fn credential_parsing() {
        let header = Credential::pasted(Some("Authorization: Bearer eyJabc my-team")).unwrap();
        assert_eq!(header.token, "eyJabc");
        assert_eq!(header.organization.as_deref(), Some("org/my-team"));

        let bare = Credential::pasted(Some("  eyJabc\torg_1a2b3c ")).unwrap();
        assert_eq!(bare.token, "eyJabc");
        assert_eq!(
            bare.organization.as_deref(),
            Some("organizations/org_1a2b3c")
        );
        assert_eq!(bare.internal_id().as_deref(), Some("org_1a2b3c"));

        let url = Credential::pasted(Some(
            "eyJabc https://app.devin.ai/org/my-team/settings/billing",
        ))
        .unwrap();
        assert_eq!(url.organization.as_deref(), Some("org/my-team"));
        assert_eq!(url.internal_id(), None);
    }

    // DevinParsingTests.organizationIsSeparateFromTheToken
    #[test]
    fn organization_is_separate() {
        let token = Credential::pasted(Some("eyJabc")).unwrap();
        assert_eq!(token.organization, None);
        assert!(token.paths().is_empty());
        assert_eq!(Credential::pasted(Some("   ")), None);
        assert_eq!(Credential::pasted(None), None);
    }

    // DevinParsingTests.candidatePathsAreOrderedAndUnique
    #[test]
    fn candidate_paths() {
        let slug = Credential::pasted(Some("eyJabc my-team")).unwrap();
        assert_eq!(
            slug.paths(),
            vec![
                "org/my-team/billing/quota/usage",
                "my-team/billing/quota/usage"
            ]
        );
        let id = Credential::pasted(Some("eyJabc org_1a2b3c")).unwrap();
        assert_eq!(
            id.paths(),
            vec![
                "org_1a2b3c/billing/quota/usage",
                "organizations/org_1a2b3c/billing/quota/usage"
            ]
        );
    }

    // DevinAccountMixingTests.endpointScopeCarriesOrganization, pastedCredentialScope
    #[test]
    fn endpoint_scope() {
        let credential = Credential::pasted(Some("auth1_test-token-0001 org_aaa")).unwrap();
        let scope = credential.endpoint_scope();
        assert_eq!(scope.organization.as_deref(), Some("organizations/org_aaa"));
        assert_eq!(
            scope.identity.as_deref(),
            Some(profile_http::fingerprint("auth1_test-token-0001").as_str())
        );
        assert!(!scope.identity.unwrap().starts_with("auth1_"));
    }

    // DevinParsingTests.endpointPercentagesAreNotInverted
    #[test]
    fn endpoint_percentages() {
        let reply = Reply::parse(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/devin-quota-usage.json"
        ))
        .unwrap();
        let windows = reply.windows();
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["devin-daily", "devin-weekly"]
        );
        assert!((windows[0].used_fraction - 0.02).abs() < 1e-4);
        assert!((windows[1].used_fraction - 0.01).abs() < 1e-4);
        assert_eq!(
            windows[0].resets_at,
            Instant::from_timestamp(1_789_372_800, 0)
        );
        assert_eq!(
            windows[1].resets_at,
            Instant::from_timestamp(1_789_891_200, 0)
        );
        assert_eq!(reply.plan_name, None);
    }

    // DevinParsingTests.noQuotaAllocationDrawsNothing
    #[test]
    fn no_quota_allocation() {
        let reply = Reply::parse(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/devin-quota-no-allocation.json"
        ))
        .unwrap();
        assert!(!reply.has_quota_allocation);
        assert!(reply.windows().is_empty());
    }

    // DevinParsingTests.endpointHandlesTheNovemberShape
    #[test]
    fn november_shape() {
        let reply = Reply::parse(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/devin-usage-2026-11.json"
        ))
        .unwrap();
        assert_eq!(reply.plan_name, None);
        assert_eq!(reply.overage_balance, Some(0.));
        let windows = reply.windows();
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["devin-weekly"]
        );
        assert_eq!(windows[0].kind, Kind::Weekly);
        assert!((windows[0].used_fraction - 0.01).abs() < 1e-4);
        assert_eq!(windows[0].resets_at, parse_iso8601("2026-11-15T08:00:00Z"));
    }

    // DevinParsingTests.endpointHandlesTheOtherShapes
    #[test]
    fn other_shapes() {
        let reply = Reply::parse(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/devin-quota-hidden.json"
        ))
        .unwrap();
        assert_eq!(reply.overage_balance, Some(2.5));
        assert_eq!(
            reply.weekly_reset_at,
            Instant::from_timestamp(1_789_891_200, 0)
        );
        let windows = reply.windows();
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["devin-weekly"]
        );
    }

    // DevinParsingTests.anUnrelatedReplyIsRefused
    #[test]
    fn unrelated_reply() {
        assert_eq!(Reply::parse(br#"{"detail":"Not Found"}"#), None);
        assert_eq!(Reply::parse(b"<html>"), None);
    }
}

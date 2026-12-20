use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, gateway};
use async_trait::async_trait;
use pulse_model::{CreditAmount, ProviderId, ProviderUsage, State, Unavailability, UsageSource};
use pulse_platform::Request;
use serde::{Deserialize, de::DeserializeOwned};

pub struct NewAPI;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::NewAPI,
    display_name: "New API",
    billing: Billing::Api,
    icon_resource: "newapi",
    credential: Credential::KeyAndAddress,
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "newapi",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[async_trait]
impl UsageProvider for NewAPI {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let scope = gateway::scope(ctx.server_address.as_deref(), ctx.credential.as_deref());
        let mut usage = read(&ctx).await;
        usage.source_scope = scope;
        usage
    }
}

enum Fetched<T> {
    Reply(T),
    Failed(Unavailability),
}

async fn get<T: DeserializeOwned>(
    ctx: &FetchContext<'_>,
    url: String,
    key: Option<&str>,
) -> Fetched<T> {
    let mut request = Request::get(url);
    if let Some(key) = key {
        request
            .headers
            .insert("Authorization".into(), format!("Bearer {key}"));
    }
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    let reply = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(reason) => return Fetched::Failed(reason),
    };
    match reply.status {
        200 => {}
        401 | 403 => return Fetched::Failed(Unavailability::ApiKeyRefused),
        429 => return Fetched::Failed(Unavailability::RateLimited),
        _ => return Fetched::Failed(Unavailability::ServerError),
    }
    match serde_json::from_slice(&reply.body) {
        Ok(reply) => Fetched::Reply(reply),
        Err(_) => Fetched::Failed(Unavailability::UnreadableReply),
    }
}

async fn read(ctx: &FetchContext<'_>) -> ProviderUsage {
    let key = match ctx.credential.as_deref().filter(|key| !key.is_empty()) {
        Some(key) => key,
        None => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyMissing);
        }
    };
    let typed = ctx.server_address.as_deref().map(str::trim).unwrap_or("");
    if typed.is_empty() {
        return ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::ServerAddressMissing,
        );
    }
    let (Some(subscription_url), Some(usage_url), Some(status_url)) = (
        url_from(typed, "/v1/dashboard/billing/subscription"),
        url_from(typed, "/v1/dashboard/billing/usage"),
        url_from(typed, "/api/status"),
    ) else {
        return ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::ServerAddressRefused,
        );
    };
    let subscription = get::<Subscription>(ctx, subscription_url, Some(key)).await;
    let usage = get::<Usage>(ctx, usage_url, Some(key)).await;
    let status = get::<Status>(ctx, status_url, None).await;

    let subscription = match subscription {
        Fetched::Reply(reply) => reply,
        Fetched::Failed(reason) => {
            return ProviderUsage::unavailable(ctx.account.clone(), reason);
        }
    };
    if is_unlimited(&subscription) {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::NoLimitsReported);
    }
    let usage = match usage {
        Fetched::Reply(reply) => reply,
        Fetched::Failed(reason) => {
            return ProviderUsage::unavailable(ctx.account.clone(), reason);
        }
    };
    let Some(remaining) = remaining(&subscription, &usage) else {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::NoLimitsReported);
    };
    let status = match status {
        Fetched::Reply(reply) => Some(reply),
        Fetched::Failed(_) => None,
    };
    let Some(currency) = currency(status.as_ref()) else {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::NoLimitsReported);
    };
    let plan = status
        .as_ref()
        .and_then(|status| status.data.as_ref())
        .and_then(|data| data.system_name.as_deref())
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    let mut provider_usage =
        ProviderUsage::new(ctx.account.clone(), State::Live, Some(ctx.env.clock.now()));
    provider_usage.plan = plan;
    provider_usage.credit_remaining = Some(CreditAmount {
        amount: remaining,
        currency,
    });
    provider_usage.has_balance = true;
    provider_usage
}

fn url_from(typed: &str, path: &str) -> Option<String> {
    gateway::root(typed, &["/v1"]).map(|root| format!("{root}{path}"))
}

#[derive(Deserialize)]
struct Subscription {
    hard_limit_usd: Option<f64>,
    soft_limit_usd: Option<f64>,
    system_hard_limit_usd: Option<f64>,
    #[allow(dead_code)]
    access_until: Option<f64>,
}

#[derive(Deserialize)]
struct Usage {
    total_usage: Option<f64>,
}

#[derive(Deserialize)]
struct Payload {
    quota_display_type: Option<String>,
    display_in_currency: Option<bool>,
    system_name: Option<String>,
}

#[derive(Deserialize)]
struct Status {
    #[allow(dead_code)]
    success: Option<bool>,
    data: Option<Payload>,
}

fn remaining(subscription: &Subscription, usage: &Usage) -> Option<f64> {
    let total = subscription
        .hard_limit_usd
        .filter(|value| value.is_finite())?;
    let used = usage.total_usage.filter(|value| value.is_finite())?;
    Some(total - used / 100.0)
}

fn is_unlimited(subscription: &Subscription) -> bool {
    const SENTINEL: f64 = 100_000_000.0;
    [
        subscription.hard_limit_usd,
        subscription.soft_limit_usd,
        subscription.system_hard_limit_usd,
    ]
    .into_iter()
    .all(|value| value == Some(SENTINEL))
}

fn currency(status: Option<&Status>) -> Option<String> {
    let payload = status?.data.as_ref()?;
    if let Some(raw) = payload.quota_display_type.as_deref() {
        let kind = raw.trim_matches([' ', '\t']).to_uppercase();
        if !kind.is_empty() {
            return match kind.as_str() {
                "USD" => Some("USD".into()),
                "CNY" => Some("CNY".into()),
                _ => None,
            };
        }
    }
    let in_currency = payload.display_in_currency?;
    in_currency.then(|| "USD".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture<T: DeserializeOwned>(name: &str) -> T {
        let bytes = match name {
            "newapi-subscription.json" => {
                include_bytes!("../../../../../Tests/PulseTests/Fixtures/newapi-subscription.json")
                    .as_slice()
            }
            "newapi-usage.json" => {
                include_bytes!("../../../../../Tests/PulseTests/Fixtures/newapi-usage.json")
                    .as_slice()
            }
            "newapi-unlimited.json" => {
                include_bytes!("../../../../../Tests/PulseTests/Fixtures/newapi-unlimited.json")
                    .as_slice()
            }
            "newapi-status-usd.json" => {
                include_bytes!("../../../../../Tests/PulseTests/Fixtures/newapi-status-usd.json")
                    .as_slice()
            }
            "newapi-status-cny.json" => {
                include_bytes!("../../../../../Tests/PulseTests/Fixtures/newapi-status-cny.json")
                    .as_slice()
            }
            "newapi-status-tokens.json" => {
                include_bytes!("../../../../../Tests/PulseTests/Fixtures/newapi-status-tokens.json")
                    .as_slice()
            }
            "newapi-status-legacy.json" => {
                include_bytes!("../../../../../Tests/PulseTests/Fixtures/newapi-status-legacy.json")
                    .as_slice()
            }
            _ => unreachable!(),
        };
        serde_json::from_slice(bytes).unwrap()
    }

    // NewAPIParsingTests.remainingIsTotalLessUsage, NewAPIParsingTests.hundredthsAreNotUnits
    #[test]
    fn remaining_is_total_less_usage() {
        let subscription: Subscription = fixture("newapi-subscription.json");
        let usage: Usage = fixture("newapi-usage.json");
        let remaining = remaining(&subscription, &usage).unwrap();
        assert!((remaining - 13.155).abs() < 0.0001);
        assert!(remaining > 0.0);
    }

    // NewAPIParsingTests.absentFiguresReportNothing
    #[test]
    fn absent_figures_report_nothing() {
        let usage: Usage = fixture("newapi-usage.json");
        let empty: Subscription = serde_json::from_str("{}").unwrap();
        assert_eq!(remaining(&empty, &usage), None);
        let subscription: Subscription = fixture("newapi-subscription.json");
        let no_usage: Usage = serde_json::from_str("{}").unwrap();
        assert_eq!(remaining(&subscription, &no_usage), None);
    }

    // NewAPIParsingTests.unlimitedIsRecognised
    #[test]
    fn unlimited_is_recognised() {
        let unlimited: Subscription = fixture("newapi-unlimited.json");
        assert!(is_unlimited(&unlimited));
        let subscription: Subscription = fixture("newapi-subscription.json");
        assert!(!is_unlimited(&subscription));
    }

    // NewAPIParsingTests.partialSentinelIsNotUnlimited
    #[test]
    fn partial_sentinel_is_not_unlimited() {
        let subscription: Subscription = serde_json::from_str(
            r#"{"hard_limit_usd": 100000000, "soft_limit_usd": 25, "system_hard_limit_usd": 25}"#,
        )
        .unwrap();
        assert!(!is_unlimited(&subscription));
    }

    // NewAPIParsingTests.currencyComesFromStatus
    #[test]
    fn currency_comes_from_status() {
        let usd: Status = fixture("newapi-status-usd.json");
        assert_eq!(currency(Some(&usd)).as_deref(), Some("USD"));
        let cny: Status = fixture("newapi-status-cny.json");
        assert_eq!(currency(Some(&cny)).as_deref(), Some("CNY"));
    }

    // NewAPIParsingTests.tokensAreNotMoney
    #[test]
    fn tokens_are_not_money() {
        let tokens: Status = fixture("newapi-status-tokens.json");
        assert_eq!(currency(Some(&tokens)), None);
    }

    // NewAPIParsingTests.legacyFlagIsRead
    #[test]
    fn legacy_flag_is_read() {
        let legacy: Status = fixture("newapi-status-legacy.json");
        assert_eq!(currency(Some(&legacy)).as_deref(), Some("USD"));
    }

    // NewAPIParsingTests.unknownUnitIsNotDollars
    #[test]
    fn unknown_unit_is_not_dollars() {
        assert_eq!(currency(None), None);
        let custom: Status =
            serde_json::from_str(r#"{"success": true, "data": {"quota_display_type": "CUSTOM"}}"#)
                .unwrap();
        assert_eq!(currency(Some(&custom)), None);
        let future: Status =
            serde_json::from_str(r#"{"success": true, "data": {"quota_display_type": "EUR"}}"#)
                .unwrap();
        assert_eq!(currency(Some(&future)), None);
        let bare: Status = serde_json::from_str(r#"{"success": true}"#).unwrap();
        assert_eq!(currency(Some(&bare)), None);
        let fallback: Status = serde_json::from_str(
            r#"{"data": {"quota_display_type": "  ", "display_in_currency": true}}"#,
        )
        .unwrap();
        assert_eq!(currency(Some(&fallback)).as_deref(), Some("USD"));
    }

    // NewAPIParsingTests.clientBaseURLIsAccepted
    #[test]
    fn client_base_url_is_accepted() {
        for typed in ["https://relay.example.com", "https://relay.example.com/v1"] {
            assert_eq!(
                url_from(typed, "/v1/dashboard/billing/usage").as_deref(),
                Some("https://relay.example.com/v1/dashboard/billing/usage"),
                "{typed}"
            );
        }
    }

    // NewAPIParsingTests.statusRouteIsNotUnderV1
    #[test]
    fn status_route_is_not_under_v1() {
        assert_eq!(
            url_from("https://relay.example.com/v1", "/api/status").as_deref(),
            Some("https://relay.example.com/api/status")
        );
    }

    // NewAPIParsingTests.sharedRuleApplies
    #[test]
    fn shared_rule_applies() {
        assert!(url_from("http://relay.example.com", "/api/status").is_none());
        assert!(url_from("https://user:pw@evil.example", "/api/status").is_none());
    }
}

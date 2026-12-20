use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{CreditAmount, ProviderId, ProviderUsage, State, Unavailability, UsageSource};
use serde::{Deserialize, Deserializer};

pub struct SiliconFlow;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::SiliconFlow,
    display_name: "SiliconFlow",
    billing: Billing::Api,
    icon_resource: "siliconcloud",
    credential: Credential::ApiKey { optional: false },
    brand_colour: Some(0x6E29F5),
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "siliconflow",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};
const ENDPOINT: &str = "https://api.siliconflow.com/v1/user/info";
const CURRENCY: &str = "USD";
const INVALID_TOKEN: i64 = 30014;
const SUCCESS: i64 = 20000;

/// A figure written as `"88.88"` or as `88.88`. Anything else is nil, never zero.
struct Amount(Option<f64>);
impl<'de> Deserialize<'de> for Amount {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let amount = match value {
            serde_json::Value::Number(number) => number.as_f64(),
            serde_json::Value::String(text) => text.trim().parse::<f64>().ok(),
            _ => None,
        };
        Ok(Self(amount))
    }
}
#[derive(Deserialize)]
struct Reply {
    code: Option<i64>,
    status: Option<bool>,
    data: Option<User>,
}
#[derive(Deserialize)]
struct User {
    #[serde(rename = "totalBalance")]
    total_balance: Option<Amount>,
}
fn reading(
    body: &[u8],
    now: chrono::DateTime<chrono::Utc>,
) -> Result<ProviderUsage, Unavailability> {
    use Unavailability::*;
    let reply: Reply = serde_json::from_slice(body).map_err(|_| UnreadableReply)?;
    let code = reply.code.ok_or(UnreadableReply)?;
    if code == INVALID_TOKEN {
        return Err(ApiKeyRefused);
    }
    if code != SUCCESS || reply.status != Some(true) {
        return Err(ServerError);
    }
    let total = reply
        .data
        .and_then(|data| data.total_balance)
        .and_then(|amount| amount.0)
        .filter(|n| n.is_finite())
        .ok_or(UnreadableReply)?;
    let mut usage = ProviderUsage::new(
        pulse_model::AccountKey::primary(ProviderId::SiliconFlow),
        State::Live,
        Some(now),
    );
    usage.credit_remaining = Some(CreditAmount {
        amount: total,
        currency: CURRENCY.into(),
    });
    usage.has_balance = true;
    Ok(usage)
}
#[async_trait]
impl UsageProvider for SiliconFlow {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let reply = match ctx
            .env
            .http
            .send(profile_http::bearer(ENDPOINT, key))
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused))
        {
            Ok(body) => body,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        match reading(&reply, ctx.env.clock.now()) {
            Ok(mut usage) => {
                usage.account = ctx.account;
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;

    fn read(json: &str) -> ProviderUsage {
        let now = DateTime::parse_from_rfc3339("2026-12-20T08:00:00.000Z")
            .map(|d| d.to_utc())
            .unwrap_or_else(|_| unreachable!());
        reading(json.as_bytes(), now).unwrap_or_else(|reason| {
            ProviderUsage::unavailable(
                pulse_model::AccountKey::primary(ProviderId::SiliconFlow),
                reason,
            )
        })
    }

    // SiliconFlowTests.balance
    #[test]
    fn balance() {
        let usage = read(
            r#"{"code":20000,"message":"OK","status":true,"data":{"balance":"0.88","chargeBalance":"88.00","totalBalance":"88.88"}}"#,
        );
        assert_eq!(usage.state, State::Live);
        assert!(usage.windows.is_empty());
        assert_eq!(
            usage.credit_remaining.map(|c| (c.amount, c.currency)),
            Some((88.88, "USD".into()))
        );
        assert!(usage.has_balance);
    }

    // SiliconFlowTests.zeroAndOverdue
    #[test]
    fn zero_and_overdue() {
        let zero = read(
            r#"{"code":20000,"message":"OK","status":true,"data":{"balance":"0","chargeBalance":"0","totalBalance":"0.00"}}"#,
        );
        assert_eq!(zero.credit_remaining.map(|c| c.amount), Some(0.));
        let overdue =
            read(r#"{"code":20000,"message":"OK","status":true,"data":{"totalBalance":"-1.25"}}"#);
        assert_eq!(overdue.credit_remaining.map(|c| c.amount), Some(-1.25));
    }

    // SiliconFlowTests.numericBalance
    #[test]
    fn numeric_balance() {
        let usage = read(r#"{"code":20000,"status":true,"data":{"totalBalance":12.5}}"#);
        assert_eq!(usage.credit_remaining.map(|c| c.amount), Some(12.5));
    }

    // SiliconFlowTests.invalidToken
    #[test]
    fn invalid_token() {
        let usage = read(r#"{"code":30014,"data":null,"message":"Token is invalid."}"#);
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::ApiKeyRefused
            }
        );
    }

    // SiliconFlowTests.failedReply
    #[test]
    fn failed_reply() {
        let usage = read(r#"{"code":20092,"message":"refused","status":false,"data":null}"#);
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::ServerError
            }
        );
    }

    // SiliconFlowTests.unreadable
    #[test]
    fn unreadable() {
        for json in [
            "not json",
            "{}",
            r#"{"code":20000,"status":true}"#,
            r#"{"code":20000,"status":true,"data":{"totalBalance":"lots"}}"#,
            r#"{"code":20000,"status":true,"data":{"balance":"0.88"}}"#,
            r#"{"code":"20000","status":true,"data":{"totalBalance":"1"}}"#,
        ] {
            let usage = read(json);
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                },
                "{json}"
            );
        }
    }
}

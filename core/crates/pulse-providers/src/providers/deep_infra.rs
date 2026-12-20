use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use serde::Deserialize;

pub struct DeepInfra;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::DeepInfra,
    display_name: "DeepInfra",
    billing: Billing::Api,
    icon_resource: "deepinfra",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "deepinfra",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://api.deepinfra.com/payment/checklist?compute_owed=true";

#[derive(Deserialize)]
struct Reply {
    #[serde(rename = "stripe_balance")]
    stripe_balance: Option<f64>,
    recent: Option<f64>,
    limit: Option<f64>,
}

fn reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(data) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let (Some(ledger), Some(recent)) = (reply.stripe_balance, reply.recent) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    if !ledger.is_finite() || !recent.is_finite() {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    }
    // A negative recent is not spend; read as none. Subtracted from zero so an
    // empty account is positive zero.
    let unbilled = recent.max(0.0);
    let available = 0.0 - (ledger + unbilled);
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    if let Some(limit) = reply.limit {
        if limit.is_finite() && limit > 0.0 {
            let fraction = unbilled / limit;
            let mut window =
                UsageWindow::new("deepinfra.spend", Kind::Spend, fraction, 30 * 86_400, None);
            window.reports_length = false;
            window.is_exhausted = fraction >= 1.0;
            usage.windows.push(window);
        }
    }
    usage.credit_remaining = Some(CreditAmount {
        amount: available,
        currency: "USD".into(),
    });
    // Swift passes Money.reported(...), which is always a string.
    usage.has_balance = true;
    usage
}

#[async_trait]
impl UsageProvider for DeepInfra {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let request = profile_http::bearer(ENDPOINT, key);
        match ctx
            .env
            .http
            .send(request)
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused))
        {
            Ok(body) => reading(&body, ctx.account, ctx.env.clock.now()),
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::ProviderId;

    fn read(json: &str) -> ProviderUsage {
        let now = chrono::DateTime::parse_from_rfc3339("2026-05-20T08:00:00.000Z")
            .expect("timestamp")
            .to_utc();
        reading(
            json.as_bytes(),
            AccountKey::primary(ProviderId::DeepInfra),
            now,
        )
    }

    // DeepInfraTests.checklist
    #[test]
    fn checklist() {
        let json = r#"{"stripe_balance":-99.75,"recent":3.94,"limit":20,"suspended":false}"#;
        let usage = read(json);
        assert_eq!(usage.state, State::Live);
        let remaining = usage.credit_remaining.expect("credit");
        assert_eq!(remaining.currency, "USD");
        assert!((remaining.amount - 95.81).abs() < 0.000_001);
        assert!(usage.has_balance);
        assert_eq!(usage.windows.len(), 1);
        let window = &usage.windows[0];
        assert_eq!(window.kind, Kind::Spend);
        assert!((window.used_fraction - 3.94 / 20.0).abs() < 0.000_001);
        assert!(!window.reports_length);
        assert_eq!(window.resets_at, None);
    }

    // DeepInfraTests.owed
    #[test]
    fn owed() {
        let usage = read(r#"{"stripe_balance":2.75,"recent":7,"limit":-1}"#);
        let remaining = usage.credit_remaining.expect("credit");
        assert_eq!(remaining.amount, -9.75);
        assert_eq!(remaining.currency, "USD");
        assert!(usage.windows.is_empty());
    }

    // DeepInfraTests.empty
    #[test]
    fn empty() {
        let usage = read(r#"{"stripe_balance":0,"recent":-1}"#);
        let amount = usage.credit_remaining.expect("credit").amount;
        assert_eq!(amount, 0.0);
        assert!(amount.is_sign_positive());
    }

    // DeepInfraTests.suspended
    #[test]
    fn suspended() {
        let usage = read(
            r#"{"stripe_balance":-5,"recent":1,"suspended":true,"suspend_reason":"Payment review"}"#,
        );
        assert!(usage.windows.is_empty());
        assert_eq!(usage.credit_remaining.expect("credit").amount, 4.0);
    }

    // DeepInfraTests.unreadable
    #[test]
    fn unreadable() {
        for json in [
            r#"{"stripe_balance":"5","recent":1}"#,
            r#"{"recent":1}"#,
            r#"{"stripe_balance":-5}"#,
            "not json",
        ] {
            assert_eq!(
                read(json).state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }
}

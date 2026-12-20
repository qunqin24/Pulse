use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, CreditAmount, Instant, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource,
};
use serde_json::Value;

pub struct Venice;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Venice,
    display_name: "Venice",
    billing: Billing::Api,
    icon_resource: "venice",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "venice",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://api.venice.ai/api/v1/billing/balance";

#[async_trait]
impl UsageProvider for Venice {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let request = profile_http::bearer(ENDPOINT, key);
        let body = match ctx
            .env
            .http
            .send(request)
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused))
        {
            Ok(body) => body,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        reading(&body, ctx.account, ctx.env.clock.now())
    }
}

enum Figure {
    Missing,
    Value(f64),
    Malformed,
}

/// Foundation's `CharacterSet.whitespaces` (tab and the Zs category).
fn is_swift_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}' | '\u{0020}' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// A number, or one written as a string; null or empty is missing.
fn figure(value: Option<&Value>) -> Figure {
    match value {
        None | Some(Value::Null) => Figure::Missing,
        Some(Value::Number(number)) => match number.as_f64() {
            Some(n) if n.is_finite() => Figure::Value(n),
            _ => Figure::Malformed,
        },
        Some(Value::String(text)) => {
            let trimmed = text.trim_matches(is_swift_whitespace);
            if trimmed.is_empty() {
                return Figure::Missing;
            }
            match trimmed.parse::<f64>() {
                Ok(parsed) if parsed.is_finite() => Figure::Value(parsed),
                _ => Figure::Malformed,
            }
        }
        Some(_) => Figure::Malformed,
    }
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let unreadable =
        || ProviderUsage::unavailable(account.clone(), Unavailability::UnreadableReply);
    let Ok(Value::Object(root)) = serde_json::from_slice::<Value>(body) else {
        return unreadable();
    };
    if !matches!(root.get("canConsume"), Some(Value::Bool(_))) {
        return unreadable();
    }
    let Some(Value::Object(balances)) = root.get("balances") else {
        return unreadable();
    };
    let currency = match root.get("consumptionCurrency") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.as_str()),
        Some(_) => return unreadable(),
    };
    let usd = match figure(balances.get("usd")) {
        Figure::Malformed => return unreadable(),
        Figure::Value(value) => Some(value),
        Figure::Missing => None,
    };
    let diem = match figure(balances.get("diem")) {
        Figure::Malformed => return unreadable(),
        Figure::Value(value) => Some(value),
        Figure::Missing => None,
    };

    let spends_diem = currency.is_some_and(|name| name.to_uppercase() == "DIEM");
    if spends_diem && diem.is_some() {
        let mut usage = ProviderUsage::new(account, State::Live, Some(now));
        usage.has_balance = true;
        return usage;
    }
    if let Some(amount) = usd {
        let mut usage = ProviderUsage::new(account, State::Live, Some(now));
        usage.has_balance = true;
        usage.credit_remaining = Some(CreditAmount {
            amount,
            currency: "USD".into(),
        });
        return usage;
    }
    if diem.is_some() {
        let mut usage = ProviderUsage::new(account, State::Live, Some(now));
        usage.has_balance = true;
        return usage;
    }
    ProviderUsage::unavailable(account, Unavailability::NoLimitsReported)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Instant {
        "2026-05-20T08:00:00Z".parse().unwrap()
    }

    fn read(json: &str) -> ProviderUsage {
        reading(
            json.as_bytes(),
            AccountKey::primary(ProviderId::Venice),
            now(),
        )
    }

    // VeniceTests.dollars
    #[test]
    fn dollars() {
        let fixture = r#"{"canConsume":true,"consumptionCurrency":"USD","balances":{"diem":null,"usd":25.75},"diemEpochAllocation":null}"#;
        let usage = read(fixture);
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == AccountKey::primary(ProviderId::Venice));
        assert!(usage.windows.is_empty());
        let credit = usage.credit_remaining.unwrap();
        assert_eq!(credit.amount, 25.75);
        assert_eq!(credit.currency, "USD");
        assert!(usage.has_balance);
    }

    // VeniceTests.diem
    #[test]
    fn diem() {
        let usage = read(
            r#"{"canConsume":true,"consumptionCurrency":"DIEM","balances":{"diem":"90.50","usd":"25.75"},"diemEpochAllocation":"100.0"}"#,
        );
        assert!(usage.windows.is_empty());
        assert!(usage.has_balance);
        assert!(usage.credit_remaining.is_none());
        assert_eq!(usage.state, State::Live);
    }

    // VeniceTests.cannotConsume
    #[test]
    fn cannot_consume() {
        let usage = read(
            r#"{"canConsume":false,"consumptionCurrency":"USD","balances":{"diem":null,"usd":100.0}}"#,
        );
        assert_eq!(usage.state, State::Live);
        assert!(usage.windows.is_empty());
        assert_eq!(usage.credit_remaining.unwrap().amount, 100.0);
    }

    // VeniceTests.unnamed
    #[test]
    fn unnamed() {
        let bundled = read(
            r#"{"canConsume":true,"consumptionCurrency":"BUNDLED_CREDITS","balances":{"diem":50,"usd":10}}"#,
        );
        assert_eq!(bundled.credit_remaining.unwrap().amount, 10.0);
        let dollars_missing = read(r#"{"canConsume":true,"balances":{"diem":50,"usd":null}}"#);
        assert!(dollars_missing.has_balance);
        assert!(dollars_missing.credit_remaining.is_none());
    }

    // VeniceTests.none
    #[test]
    fn none() {
        assert_eq!(
            read(r#"{"canConsume":true,"balances":{"diem":null,"usd":""}}"#).state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // VeniceTests.unreadable
    #[test]
    fn unreadable() {
        for json in [
            "not json",
            "[]",
            "{}",
            r#"{"canConsume":"yes","balances":{"usd":1}}"#,
            r#"{"canConsume":true}"#,
            r#"{"canConsume":true,"balances":[]}"#,
            r#"{"canConsume":true,"balances":{"usd":"lots"}}"#,
            r#"{"canConsume":true,"balances":{"usd":true}}"#,
            r#"{"canConsume":true,"consumptionCurrency":7,"balances":{"usd":1}}"#,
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

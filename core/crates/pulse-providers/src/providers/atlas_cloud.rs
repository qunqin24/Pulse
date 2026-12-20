use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{CreditAmount, ProviderId, ProviderUsage, State, Unavailability, UsageSource};
use serde::Deserialize;

pub struct AtlasCloud;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::AtlasCloud,
    display_name: "Atlas Cloud",
    billing: Billing::Api,
    icon_resource: "atlascloud",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "atlas-cloud",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[derive(Deserialize)]
struct Reply {
    object: Option<String>,
    scope: Option<String>,
    available: Option<Available>,
}

#[derive(Deserialize)]
struct Available {
    value: Option<String>,
    currency: Option<String>,
}

/// CharacterSet.whitespaces: Unicode category Zs and tab.
fn is_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\u{0020}' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

fn decode(body: &[u8]) -> Result<(f64, String), Unavailability> {
    let reply: Reply = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    if reply.object.as_deref() != Some("balance") || reply.scope.as_deref() != Some("account") {
        return Err(Unavailability::UnreadableReply);
    }
    let available = reply.available.ok_or(Unavailability::UnreadableReply)?;
    let text = available
        .value
        .as_deref()
        .map(|v| v.trim_matches(is_whitespace))
        .ok_or(Unavailability::UnreadableReply)?;
    let amount: f64 = text.parse().map_err(|_| Unavailability::UnreadableReply)?;
    if !amount.is_finite() {
        return Err(Unavailability::UnreadableReply);
    }
    let raw_currency = available
        .currency
        .as_deref()
        .map(|v| v.trim_matches(is_whitespace))
        .ok_or(Unavailability::UnreadableReply)?;
    let currency = raw_currency.to_uppercase();
    if currency.chars().count() != 3 || !currency.chars().all(|c| c.is_alphabetic()) {
        return Err(Unavailability::UnreadableReply);
    }
    Ok((amount, currency))
}

#[async_trait]
impl UsageProvider for AtlasCloud {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let request = profile_http::bearer("https://api.atlascloud.ai/public/v1/balance", key);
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
        match decode(&body) {
            Ok((amount, currency)) => {
                let now = ctx.env.clock.now();
                let mut usage = ProviderUsage::new(ctx.account, State::Live, Some(now));
                usage.has_balance = true;
                usage.credit_remaining = Some(CreditAmount { amount, currency });
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // AtlasCloudTests.balance, AtlasCloudTests.negative
    #[test]
    fn reading() {
        let (amount, currency) = decode(
            br#"{"object":"balance","scope":"account","available":{"value":"42.50","currency":"usd"}}"#,
        )
        .unwrap();
        assert_eq!(amount, 42.5);
        assert_eq!(currency, "USD");

        let (amount, _) = decode(
            br#"{"object":"balance","scope":"account","available":{"value":"-3.25","currency":"usd"}}"#,
        )
        .unwrap();
        assert_eq!(amount, -3.25);
    }

    // AtlasCloudTests.unreadable
    #[test]
    fn unreadable() {
        for json in [
            "not json",
            r#"{"object":"balance","scope":"team","available":{"value":"1","currency":"usd"}}"#,
            r#"{"object":"balance","scope":"account","available":{"value":"lots","currency":"usd"}}"#,
            r#"{"object":"balance","scope":"account","available":{"value":"1","currency":"dollars"}}"#,
            r#"{"object":"balance","scope":"account","available":{"value":1,"currency":"usd"}}"#,
            r#"{"object":"list"}"#,
        ] {
            assert_eq!(
                decode(json.as_bytes()).unwrap_err(),
                Unavailability::UnreadableReply
            );
        }
    }
}

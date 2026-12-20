use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{ProviderId, ProviderUsage, State, Unavailability, UnitBalance, UsageSource};
use serde::Deserialize;
use serde_json::Value;

pub struct Poe;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Poe,
    display_name: "Poe",
    billing: Billing::Api,
    icon_resource: "poe",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "poe",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: true,
};

#[derive(Deserialize)]
struct Reply {
    #[serde(rename = "current_point_balance")]
    points: Option<Value>,
}

/// CharacterSet.whitespaces: Unicode category Zs and tab.
fn is_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\u{0020}' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

fn decode(body: &[u8]) -> Result<f64, Unavailability> {
    let reply: Reply = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    let points = match reply.points {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.trim_matches(is_whitespace).parse::<f64>().ok(),
        _ => None,
    };
    match points {
        Some(points) if points.is_finite() => Ok(points),
        _ => Err(Unavailability::UnreadableReply),
    }
}

#[async_trait]
impl UsageProvider for Poe {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let request = profile_http::bearer("https://api.poe.com/usage/current_balance", key);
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
            Ok(points) => {
                let now = ctx.env.clock.now();
                let mut usage = ProviderUsage::new(ctx.account, State::Live, Some(now));
                usage.has_balance = true;
                usage.unit_balance = Some(UnitBalance {
                    amount: points,
                    unit: "points".into(),
                    reserved: None,
                });
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // PoeTests.balance, PoeTests.string
    #[test]
    fn reading() {
        assert_eq!(
            decode(br#"{"current_point_balance":1234567}"#).unwrap(),
            1234567.
        );
        assert_eq!(
            decode(br#"{"current_point_balance":" 250 "}"#).unwrap(),
            250.
        );
    }

    // PoeTests.unreadable
    #[test]
    fn unreadable() {
        for json in [
            "not json",
            "[]",
            "{}",
            r#"{"current_point_balance":"many"}"#,
            r#"{"current_point_balance":null}"#,
        ] {
            assert_eq!(
                decode(json.as_bytes()).unwrap_err(),
                Unavailability::UnreadableReply
            );
        }
    }
}

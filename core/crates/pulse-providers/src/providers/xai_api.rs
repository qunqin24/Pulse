use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, CreditAmount, Instant, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource,
};
use pulse_platform::Request;
use serde::Deserialize;
use url::Url;

pub struct XaiAPI;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::XaiAPI,
    display_name: "xAI API",
    billing: Billing::Api,
    icon_resource: "xai",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "xai-api",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

fn is_swift_whitespace(c: char) -> bool {
    c.is_whitespace()
        && !matches!(
            c,
            '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
        )
}

fn credential(text: &str) -> Option<(String, String)> {
    let (team, key) = text.split_once(':')?;
    let team = team.trim_matches(is_swift_whitespace);
    let key = key.trim_matches(is_swift_whitespace);
    if team.is_empty() || key.is_empty() || team.contains('/') || team == "." || team == ".." {
        return None;
    }
    Some((team.to_owned(), key.to_owned()))
}

fn endpoint(team: &str) -> Option<String> {
    let mut url = Url::parse("https://management-api.x.ai").ok()?;
    url.path_segments_mut()
        .ok()?
        .extend(["v1", "billing", "teams", team, "prepaid", "balance"]);
    Some(url.into())
}

#[derive(Deserialize)]
struct Reply {
    total: Option<Total>,
}

#[derive(Deserialize)]
struct Total {
    val: Option<String>,
}

fn is_cent_amount(text: &str) -> bool {
    let mut chars = text.chars().peekable();
    if chars.peek() == Some(&'-') {
        chars.next();
    }
    let mut digits = false;
    while let Some(c) = chars.peek().copied() {
        if c.is_ascii_digit() {
            digits = true;
            chars.next();
        } else {
            break;
        }
    }
    if !digits {
        return false;
    }
    match chars.next() {
        None => true,
        Some('.') => {
            let mut fraction = false;
            for c in chars {
                if !c.is_ascii_digit() {
                    return false;
                }
                fraction = true;
            }
            fraction
        }
        Some(_) => false,
    }
}

fn reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(data) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(raw) = reply.total.and_then(|total| total.val) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let raw = raw.trim_matches(is_swift_whitespace);
    if !is_cent_amount(raw) {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    }
    let Ok(cents) = raw.parse::<f64>() else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let dollars = -cents / 100.0;
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.credit_remaining = Some(CreditAmount {
        amount: dollars,
        currency: "USD".into(),
    });
    usage.has_balance = true;
    usage
}

#[async_trait]
impl UsageProvider for XaiAPI {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(text) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let Some((team, key)) = credential(text) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyRefused);
        };
        let Some(url) = endpoint(&team) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyRefused);
        };
        let request: Request = profile_http::bearer(url, &key);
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

    fn read(json: &str) -> ProviderUsage {
        let now = chrono::DateTime::parse_from_rfc3339("2026-05-20T08:00:00.000Z")
            .expect("timestamp")
            .to_utc();
        reading(
            json.as_bytes(),
            AccountKey::primary(ProviderId::XaiAPI),
            now,
        )
    }

    // XAIAPITests.balance
    #[test]
    fn balance() {
        let usage = read(r#"{"total":{"val":"-1234"}}"#);
        assert_eq!(usage.state, State::Live);
        assert!(usage.windows.is_empty());
        let remaining = usage.credit_remaining.expect("credit");
        assert_eq!(remaining.amount, 12.34);
        assert_eq!(remaining.currency, "USD");
        assert!(usage.has_balance);
    }

    // XAIAPITests.unreadable
    #[test]
    fn unreadable() {
        for json in [
            r#"{"total":{"val":"12.3.4"}}"#,
            r#"{"total":{"val":""}}"#,
            r#"{"total":{}}"#,
            "{}",
            "nope",
        ] {
            assert_eq!(
                read(json).state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // XAIAPITests.credential
    #[test]
    fn credential_and_endpoint() {
        let parsed = credential(" team-1 : xai-key:with:colons ").expect("credential");
        assert_eq!(parsed.0, "team-1");
        assert_eq!(parsed.1, "xai-key:with:colons");
        assert_eq!(credential("no-colon"), None);
        assert_eq!(credential(":key"), None);
        assert_eq!(credential("a/b:key"), None);
        assert_eq!(credential("..:key"), None);
        assert_eq!(
            endpoint("team 1").as_deref(),
            Some("https://management-api.x.ai/v1/billing/teams/team%201/prepaid/balance")
        );
    }
}

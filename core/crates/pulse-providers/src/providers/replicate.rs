use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, CreditAmount, Instant, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource,
};
use pulse_platform::Request;
use regex::Regex;
use serde_json::Value;
use std::collections::VecDeque;
use std::time::Duration;

pub struct Replicate;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Replicate,
    display_name: "Replicate",
    billing: Billing::Api,
    icon_resource: "replicate",
    credential: Credential::SessionCookie {
        host: "replicate.com",
        cookies: &["sessionid", "csrftoken"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "replicate",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const BILLING_PAGE: &str = "https://replicate.com/account/billing";

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Account {
    is_organization: bool,
    username: String,
}

impl Account {
    fn credit_url(&self) -> String {
        let kind = if self.is_organization {
            "organizations"
        } else {
            "users"
        };
        format!(
            "https://replicate.com/api/{kind}/{}/unused-credit",
            path_segment(&self.username)
        )
    }
}

fn path_segment(raw: &str) -> String {
    let mut out = String::new();
    for byte in raw.bytes() {
        let keep = byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@".contains(&byte);
        if keep {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
enum PageAccount {
    Found(Account),
    SignedOut,
    Unrecognized,
}

fn matches(pattern: &str, text: &str) -> bool {
    Regex::new(&format!("(?i){pattern}"))
        .ok()
        .is_some_and(|regex| regex.is_match(text))
}

fn account_in_billing_page(html: &str) -> PageAccount {
    if let Ok(scripts) = Regex::new(r"(?is)<script\b([^>]*)>([\s\S]*?)</script\s*>") {
        for captures in scripts.captures_iter(html) {
            let (Some(attributes), Some(body)) = (captures.get(1), captures.get(2)) else {
                continue;
            };
            let attributes = attributes.as_str();
            let is_props = matches(r#"\bid\s*=\s*"react-component-props[^"']*""#, attributes)
                || matches(r#"\bid\s*=\s*'react-component-props[^"']*'"#, attributes);
            let is_json = matches(r#"\btype\s*=\s*"application/json""#, attributes)
                || matches(r#"\btype\s*=\s*'application/json'"#, attributes);
            if !is_props || !is_json {
                continue;
            }
            let Ok(payload) = serde_json::from_str::<Value>(body.as_str()) else {
                continue;
            };
            let mut queue = VecDeque::new();
            queue.push_back(&payload);
            let mut visited = 0usize;
            while let Some(item) = queue.pop_front() {
                if visited >= 4_000 {
                    break;
                }
                visited += 1;
                if let Some(object) = item.as_object() {
                    if let Some(candidate) = object.get("account").and_then(Value::as_object) {
                        if let Some(kind) = candidate.get("kind").and_then(Value::as_str) {
                            if kind == "user" || kind == "organization" {
                                if let Some(name) = candidate
                                    .get("username")
                                    .and_then(Value::as_str)
                                    .map(|name| name.trim_matches([' ', '\t']))
                                    .filter(|name| !name.is_empty())
                                {
                                    return PageAccount::Found(Account {
                                        is_organization: kind == "organization",
                                        username: name.to_owned(),
                                    });
                                }
                            }
                        }
                    }
                }
                match item {
                    Value::Array(items) => {
                        for child in items {
                            if child.is_array() || child.is_object() {
                                queue.push_back(child);
                            }
                        }
                    }
                    Value::Object(map) => {
                        for child in map.values() {
                            if child.is_array() || child.is_object() {
                                queue.push_back(child);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let sign_in = matches(r"<title>\s*Sign in\s*\|\s*Replicate\s*</title>", html);
    let github = matches(r#"<a\b[^>]*\bhref="/login/github/(\?[^"]*)?""#, html)
        || matches(r"<a\b[^>]*\bhref='/login/github/(\?[^']*)?'", html);
    if sign_in && github {
        PageAccount::SignedOut
    } else {
        PageAccount::Unrecognized
    }
}

fn is_decimal(text: &str) -> bool {
    match text.split_once('.') {
        None => !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()),
        Some((before, after)) => {
            !before.is_empty()
                && !after.is_empty()
                && before.bytes().all(|byte| byte.is_ascii_digit())
                && after.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

fn reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(root) = serde_json::from_slice::<Value>(data) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(root) = root.as_object() else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let credit = match root.get("unused_credit") {
        None | Some(Value::Null) => {
            return unavailable(account, Unavailability::NoLimitsReported);
        }
        Some(Value::String(text)) => {
            let trimmed = text.trim_matches([' ', '\t']);
            if !is_decimal(trimmed) {
                return unavailable(account, Unavailability::UnreadableReply);
            }
            let Ok(value) = trimmed.parse::<f64>() else {
                return unavailable(account, Unavailability::UnreadableReply);
            };
            if !value.is_finite() {
                return unavailable(account, Unavailability::UnreadableReply);
            }
            value
        }
        Some(Value::Number(number)) => {
            let Some(value) = number
                .as_f64()
                .filter(|value| value.is_finite() && *value >= 0.0)
            else {
                return unavailable(account, Unavailability::UnreadableReply);
            };
            value
        }
        Some(_) => return unavailable(account, Unavailability::UnreadableReply),
    };
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.has_balance = true;
    usage.credit_remaining = Some(CreditAmount {
        amount: credit,
        currency: "USD".into(),
    });
    usage
}

fn request(url: &str, cookie: &str, accept: &str) -> Request {
    let mut request = Request::get(url);
    request.headers.insert("Cookie".into(), cookie.into());
    request.headers.insert("Accept".into(), accept.into());
    request.timeout = Duration::from_secs(15);
    request
}

async fn get(
    ctx: &FetchContext<'_>,
    url: &str,
    cookie: &str,
    accept: &str,
) -> Result<Vec<u8>, Unavailability> {
    match ctx.env.http.send(request(url, cookie, accept)).await {
        Ok(reply) => profile_http::classify(reply, Unavailability::SessionExpired),
        Err(_) => Err(Unavailability::Unreachable),
    }
}

#[async_trait]
impl UsageProvider for Replicate {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx.trimmed_credential() else {
            return unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let page = match get(&ctx, BILLING_PAGE, cookie, "text/html").await {
            Ok(data) => data,
            Err(reason) => return unavailable(ctx.account, reason),
        };
        let owner = match account_in_billing_page(&String::from_utf8_lossy(&page)) {
            PageAccount::SignedOut => {
                return unavailable(ctx.account, Unavailability::SessionExpired);
            }
            PageAccount::Unrecognized => {
                return unavailable(ctx.account, Unavailability::UnreadableReply);
            }
            PageAccount::Found(account) => account,
        };
        let body = match get(&ctx, &owner.credit_url(), cookie, "application/json").await {
            Ok(data) => data,
            Err(reason) => return unavailable(ctx.account, reason),
        };
        reading(&body, ctx.account, ctx.env.clock.now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;
    use pulse_model::ProviderId;

    const USER_PAGE: &str = r#"<html><head><title>Billing | Replicate</title></head><body>
    <script type="application/json" id="react-component-props-billing-page">
    {"page":{"account":{"kind":"user","username":"demo-user"}}}
    </script></body></html>"#;

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::Replicate)
    }
    fn now() -> Instant {
        DateTime::from_timestamp(1_788_000_000, 0).unwrap_or_default()
    }

    // ReplicateTests.balance
    #[test]
    fn balance() {
        let data =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/replicate-unused-credit.json");
        let usage = reading(data, account(), now());
        assert_eq!(usage.state, State::Live);
        assert!(usage.windows.is_empty());
        let credit = usage.credit_remaining.as_ref();
        assert_eq!(credit.map(|c| c.amount), Some(80.0));
        assert_eq!(credit.map(|c| c.currency.as_str()), Some("USD"));
    }

    // ReplicateTests.userAccount
    #[test]
    fn user_account() {
        let found = account_in_billing_page(USER_PAGE);
        assert_eq!(
            found,
            PageAccount::Found(Account {
                is_organization: false,
                username: "demo-user".into()
            })
        );
        if let PageAccount::Found(account) = found {
            assert_eq!(
                account.credit_url(),
                "https://replicate.com/api/users/demo-user/unused-credit"
            );
        }
    }

    // ReplicateTests.organization
    #[test]
    fn organization() {
        let page = r#"
        <script id='react-component-props-layout' type='application/json'>
        {"layout":{"nested":[{"x":1},{"account":{"kind":"organization","username":"demo org"}}]}}
        </script>
        "#;
        match account_in_billing_page(page) {
            PageAccount::Found(account) => assert_eq!(
                account.credit_url(),
                "https://replicate.com/api/organizations/demo%20org/unused-credit"
            ),
            other => panic!("unexpected {other:?}"),
        }
    }

    // ReplicateTests.otherScripts
    #[test]
    fn other_scripts() {
        let page = r#"
        <script type="application/json" id="analytics">{"account":{"kind":"user","username":"someone"}}</script>
        <script id="react-component-props-x">{"account":{"kind":"user","username":"no-type"}}</script>
        "#;
        assert_eq!(account_in_billing_page(page), PageAccount::Unrecognized);
    }

    // ReplicateTests.signedOut
    #[test]
    fn signed_out_page() {
        let page = r#"
        <html><head><title>Sign in | Replicate</title></head>
        <body><a class="btn" href="/login/github/?next=/account/billing">Sign in with GitHub</a></body></html>
        "#;
        assert_eq!(account_in_billing_page(page), PageAccount::SignedOut);
        assert_eq!(
            account_in_billing_page("<title>Sign in | Replicate</title>"),
            PageAccount::Unrecognized
        );
    }

    // ReplicateTests.unreadable
    #[test]
    fn unreadable() {
        for text in [
            r#"{"unused_credit":"NaN"}"#,
            r#"{"unused_credit":"-1"}"#,
            r#"{"unused_credit":""}"#,
            r#"{"unused_credit":true}"#,
            r#"{"unused_credit":-3}"#,
            "<html>unavailable</html>",
            "[]",
        ] {
            let usage = reading(text.as_bytes(), account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // ReplicateTests.keptCookies
    #[test]
    fn cookie_metadata() {
        let cookies = match META.credential {
            Credential::SessionCookie { host, cookies } => {
                assert_eq!(host, "replicate.com");
                cookies
            }
            _ => &[],
        };
        assert_eq!(cookies, ["sessionid", "csrftoken"]);
    }

    // ReplicateTests.noBalance
    #[test]
    fn no_balance() {
        let empty = reading(b"{}", account(), now());
        assert_eq!(
            empty.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
        let number = reading(br#"{"unused_credit":12.5}"#, account(), now());
        assert_eq!(
            number.credit_remaining.as_ref().map(|c| c.amount),
            Some(12.5)
        );
    }
}

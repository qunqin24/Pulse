use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use serde_json::{Map, Value};

pub struct KiloCode;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::KiloCode,
    display_name: "Kilo Code",
    billing: Billing::Subscription,
    icon_resource: "kilocode",
    credential: Credential::ApiKey { optional: true },
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::ApiKey,
        UsageSource::SavedLogin,
    ],
    sites: &[],
    setup_slug: "kilo-code",
    discovery_paths: &[
        ".local/share/kilo",
        "Library/Application Support/Code/User/globalStorage/kilocode.kilo-code",
    ],
    reports_spendable_balance: true,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://app.kilo.ai/api/trpc/user.getCreditBlocks,kiloPass.getState?batch=1&input=%7B%220%22%3A%7B%22json%22%3Anull%7D%2C%221%22%3A%7B%22json%22%3Anull%7D%7D";

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|s| !s.is_empty())?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.to_utc())
}

fn trim_spaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c == ' '
            || c == '\t'
            || c == '\u{00A0}'
            || c == '\u{1680}'
            || ('\u{2000}'..='\u{200A}').contains(&c)
            || c == '\u{202F}'
            || c == '\u{205F}'
            || c == '\u{3000}'
    })
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => trim_spaces(text).parse::<f64>().ok(),
        _ => None,
    }
}

fn payload(entry: &Map<String, Value>) -> Option<&Map<String, Value>> {
    let data = entry.get("result")?.as_object()?.get("data")?.as_object()?;
    if data.contains_key("json") {
        data.get("json").and_then(Value::as_object)
    } else {
        Some(data)
    }
}

fn balance(blocks: &Map<String, Value>) -> Option<f64> {
    let micro = if let Some(total) = number(blocks.get("totalBalance_mUsd")) {
        Some(total)
    } else {
        let left: Vec<f64> = blocks
            .get("creditBlocks")
            .and_then(Value::as_array)
            .and_then(|items| {
                items
                    .iter()
                    .map(Value::as_object)
                    .collect::<Option<Vec<_>>>()
            })
            .map(|objects| {
                objects
                    .into_iter()
                    .filter_map(|object| number(object.get("balance_mUsd")))
                    .collect()
            })
            .unwrap_or_default();
        if left.is_empty() {
            None
        } else {
            Some(left.into_iter().fold(0.0, |sum, value| sum + value))
        }
    }?;
    if !micro.is_finite() || micro < 0.0 {
        return None;
    }
    Some(micro / 1_000_000.0)
}

fn window(subscription: &Map<String, Value>) -> Option<UsageWindow> {
    let used = number(subscription.get("currentPeriodUsageUsd"))
        .filter(|value| value.is_finite() && *value >= 0.0)?;
    let base = number(subscription.get("currentPeriodBaseCreditsUsd"))
        .filter(|value| value.is_finite() && *value >= 0.0)?;
    let bonus = number(subscription.get("currentPeriodBonusCreditsUsd"))
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(0.0);
    let size = base + bonus;
    if size <= 0.0 || size.is_nan() {
        return None;
    }
    let resets_at = parse_date(subscription.get("nextBillingAt").and_then(Value::as_str));
    let mut window = UsageWindow::new(
        "kilocode.pass",
        Kind::Credits,
        used / size,
        30 * 86_400,
        resets_at,
    );
    window.reports_length = false;
    window.is_exhausted = used >= size;
    Some(window)
}

fn tier(tier: &str) -> Option<&'static str> {
    match tier {
        "tier_19" => Some("Starter"),
        "tier_49" => Some("Pro"),
        "tier_199" => Some("Expert"),
        _ => None,
    }
}

fn reading(
    body: &[u8],
    account: AccountKey,
    refused: Unavailability,
    now: Instant,
) -> ProviderUsage {
    let Ok(root) = serde_json::from_slice::<Value>(body) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let entries: [Option<&Map<String, Value>>; 2] = match &root {
        Value::Array(items) => [
            items.first().and_then(Value::as_object),
            items.get(1).and_then(Value::as_object),
        ],
        Value::Object(map) => [
            map.get("0").and_then(Value::as_object),
            map.get("1").and_then(Value::as_object),
        ],
        _ => {
            return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
        }
    };
    let has_reply = entries
        .iter()
        .flatten()
        .any(|entry| entry.contains_key("result") || entry.contains_key("error"));
    if !has_reply {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    }
    for entry in entries.iter().flatten() {
        let Some(error) = entry.get("error") else {
            continue;
        };
        let text = error.to_string().to_lowercase();
        let reason = if text.contains("unauthorized") || text.contains("forbidden") {
            refused
        } else {
            Unavailability::UnreadableReply
        };
        return ProviderUsage::unavailable(account, reason);
    }
    let [first_entry, second_entry] = entries;
    let blocks = first_entry.and_then(payload);
    let pass = second_entry.and_then(payload);
    let balance = blocks.and_then(balance);
    let subscription = pass
        .and_then(|pass| pass.get("subscription"))
        .and_then(Value::as_object);
    let windows: Vec<UsageWindow> = subscription.and_then(window).into_iter().collect();
    if windows.is_empty() && balance.is_none() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let plan = subscription.map(|subscription| {
        subscription
            .get("tier")
            .and_then(Value::as_str)
            .and_then(tier)
            .unwrap_or("Kilo Pass")
            .to_owned()
    });
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    if let Some(amount) = balance {
        usage.credit_remaining = Some(CreditAmount {
            amount,
            currency: "USD".into(),
        });
        usage.has_balance = true;
    }
    usage
}

fn saved_token_from(data: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(data).ok()?;
    let root = value.as_object()?;
    let token = root
        .get("kilo")?
        .as_object()?
        .get("access")?
        .as_str()?
        .trim_matches(char::is_whitespace);
    (!token.is_empty()).then(|| token.to_owned())
}

fn saved_login_data(ctx: &FetchContext<'_>) -> Option<Vec<u8>> {
    let path = ctx
        .env
        .paths
        .home()
        .join(".local")
        .join("share")
        .join("kilo")
        .join("auth.json");
    ctx.env.files.read(&path)
}

#[async_trait]
impl UsageProvider for KiloCode {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        use Unavailability::*;
        let (key, refused) = if ctx.source != UsageSource::SavedLogin {
            if let Some(pasted) = ctx.trimmed_credential() {
                (pasted.to_owned(), ApiKeyRefused)
            } else if ctx.source == UsageSource::ApiKey {
                return ProviderUsage::unavailable(ctx.account, ApiKeyMissing);
            } else {
                let Some(data) = saved_login_data(&ctx) else {
                    return ProviderUsage::unavailable(ctx.account, ApiKeyMissing);
                };
                let Some(saved) = saved_token_from(&data) else {
                    return ProviderUsage::unavailable(ctx.account, LocalLoginMissing);
                };
                (saved, LocalLoginExpired)
            }
        } else {
            let Some(data) = saved_login_data(&ctx) else {
                return ProviderUsage::unavailable(ctx.account, LocalLoginMissing);
            };
            let Some(saved) = saved_token_from(&data) else {
                return ProviderUsage::unavailable(ctx.account, LocalLoginMissing);
            };
            (saved, LocalLoginExpired)
        };
        let result = ctx
            .env
            .http
            .send(profile_http::bearer(ENDPOINT, &key))
            .await
            .and_then(|reply| profile_http::classify(reply, refused));
        match result {
            Ok(body) => reading(&body, ctx.account, refused, ctx.env.clock.now()),
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // KiloCodeTests.savedToken
    #[test]
    fn saved_tokens() {
        assert_eq!(
            saved_token_from(br#"{"kilo":{"type":"oauth","access":" tok "}}"#).as_deref(),
            Some("tok")
        );
        assert_eq!(saved_token_from(br#"{"kilo":{"access":""}}"#), None);
        assert_eq!(saved_token_from(br#"{"openai":{"access":"x"}}"#), None);
    }

    fn key() -> AccountKey {
        AccountKey::primary(ProviderId::KiloCode)
    }

    fn at() -> Instant {
        chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap_or_default()
    }

    // KiloCodeTests.passAndBalance
    #[test]
    fn pass_and_balance() {
        let body =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/kilo-code-trpc-batch.json");
        let usage = reading(body, key(), Unavailability::ApiKeyRefused, at());
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("Starter"));
        assert_eq!(usage.windows.len(), 1);
        let pass = &usage.windows[0];
        assert_eq!(pass.kind, Kind::Credits);
        assert_eq!(pass.used_fraction, 0.25);
        assert!(!pass.reports_length);
        assert_eq!(pass.resets_at, parse_date(Some("2026-03-28T04:00:00.000Z")));
        assert_eq!(
            usage
                .credit_remaining
                .as_ref()
                .map(|credit| (credit.amount, credit.currency.as_str())),
            Some((12.75, "USD"))
        );
        assert!(usage.has_balance);
    }

    // KiloCodeTests.balanceFromBlocks
    #[test]
    fn balance_from_blocks() {
        let body = br#"[{"result":{"data":{"creditBlocks":[{"balance_mUsd":1500000},{"balance_mUsd":500000}]}}},{"result":{"data":{"subscription":null}}}]"#;
        let usage = reading(body, key(), Unavailability::ApiKeyRefused, at());
        assert_eq!(
            usage
                .credit_remaining
                .as_ref()
                .map(|credit| (credit.amount, credit.currency.as_str())),
            Some((2.0, "USD"))
        );
        assert!(usage.windows.is_empty());
        assert_eq!(usage.plan, None);
        assert!(usage.has_balance);
    }

    // KiloCodeTests.unknownTier
    #[test]
    fn unknown_tier() {
        let body = br#"{"0":{"result":{"data":{"json":{"totalBalance_mUsd":0}}}},"1":{"result":{"data":{"json":{"subscription":{"tier":"tier_999","currentPeriodUsageUsd":1,"currentPeriodBaseCreditsUsd":4}}}}}}"#;
        let usage = reading(body, key(), Unavailability::ApiKeyRefused, at());
        assert_eq!(usage.plan.as_deref(), Some("Kilo Pass"));
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.25]
        );
        assert_eq!(
            usage
                .credit_remaining
                .as_ref()
                .map(|credit| (credit.amount, credit.currency.as_str())),
            Some((0.0, "USD"))
        );
    }

    // KiloCodeTests.noFigures
    #[test]
    fn no_figures() {
        for body in [
            &br#"[{"result":{"data":{"totalBalance_mUsd":-5}}},{"result":{"data":{"subscription":{"tier":"tier_19","currentPeriodUsageUsd":3,"currentPeriodBaseCreditsUsd":0}}}}]"#[..],
            &br#"[{"result":{"data":{}}},{"result":{"data":{"subscription":{"currentPeriodBaseCreditsUsd":19}}}}]"#[..],
        ] {
            assert_eq!(
                reading(body, key(), Unavailability::ApiKeyRefused, at()).state,
                State::Unavailable {
                    reason: Unavailability::NoLimitsReported
                }
            );
        }
    }

    // KiloCodeTests.procedureErrors
    #[test]
    fn procedure_errors() {
        let refused = br#"[{"error":{"json":{"message":"UNAUTHORIZED","data":{"code":"UNAUTHORIZED","httpStatus":401}}}},{"result":{"data":{"subscription":null}}}]"#;
        assert_eq!(
            reading(refused, key(), Unavailability::ApiKeyRefused, at()).state,
            State::Unavailable {
                reason: Unavailability::ApiKeyRefused
            }
        );
        assert_eq!(
            reading(refused, key(), Unavailability::LocalLoginExpired, at()).state,
            State::Unavailable {
                reason: Unavailability::LocalLoginExpired
            }
        );
        let broken = br#"[{"result":{"data":{"totalBalance_mUsd":1}}},{"error":{"json":{"message":"Internal","data":{"code":"INTERNAL_SERVER_ERROR"}}}}]"#;
        assert_eq!(
            reading(broken, key(), Unavailability::ApiKeyRefused, at()).state,
            State::Unavailable {
                reason: Unavailability::UnreadableReply
            }
        );
    }

    // KiloCodeTests.unreadable
    #[test]
    fn unreadable() {
        for body in [&b"not json"[..], &b"[]"[..], &b"{}"[..], &b"[1,2]"[..]] {
            assert_eq!(
                reading(body, key(), Unavailability::ApiKeyRefused, at()).state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    #[test]
    fn string_figures_and_known_tiers() {
        let body = br#"[{"result":{"data":{"totalBalance_mUsd":"2500000"}}},{"result":{"data":{"subscription":{"tier":"tier_49","currentPeriodUsageUsd":"1","currentPeriodBaseCreditsUsd":"4","currentPeriodBonusCreditsUsd":"0"}}}}]"#;
        let usage = reading(body, key(), Unavailability::ApiKeyRefused, at());
        assert_eq!(usage.plan.as_deref(), Some("Pro"));
        assert_eq!(
            usage
                .credit_remaining
                .as_ref()
                .map(|credit| (credit.amount, credit.currency.as_str())),
            Some((2.5, "USD"))
        );
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.25]
        );
    }
}

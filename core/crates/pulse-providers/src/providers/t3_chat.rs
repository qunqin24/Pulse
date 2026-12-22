use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use serde_json::{Map, Value};
use url::Url;

pub struct T3Chat;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::T3Chat,
    display_name: "T3 Chat",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::SessionCookie {
        host: "t3.chat",
        cookies: &["wos-session", "_vcrcs"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "t3-chat",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const INPUT: &str =
    r#"{"0":{"json":{"sessionId":null},"meta":{"values":{"sessionId":["undefined"]}}}}"#;

fn endpoint() -> Result<String, Unavailability> {
    let mut url = Url::parse("https://t3.chat/api/trpc/getCustomerData")
        .map_err(|_| Unavailability::UnreadableReply)?;
    url.query_pairs_mut()
        .append_pair("batch", "1")
        .append_pair("input", INPUT);
    Ok(url.into())
}

#[async_trait]
impl UsageProvider for T3Chat {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx.trimmed_credential().map(str::to_owned) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let url = match endpoint() {
            Ok(url) => url,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let mut request = pulse_platform::Request::get(url);
        request.headers.insert("Cookie".into(), cookie);
        request.headers.insert("Accept".into(), "*/*".into());
        request
            .headers
            .insert("Origin".into(), "https://t3.chat".into());
        request.headers.insert(
            "Referer".into(),
            "https://t3.chat/settings/customization".into(),
        );
        request
            .headers
            .insert("trpc-accept".into(), "application/jsonl".into());
        request
            .headers
            .insert("x-trpc-source".into(), "web-client".into());
        request.headers.insert("x-trpc-batch".into(), "true".into());
        let result = match ctx.env.http.send(request).await {
            Ok(reply) => profile_http::classify(reply, Unavailability::SessionExpired),
            Err(reason) => Err(reason),
        };
        match result.and_then(|data| reading(&data, &ctx.account, ctx.env.clock.now())) {
            Ok(usage) => usage,
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

fn reading(
    data: &[u8],
    account: &AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    let text = std::str::from_utf8(data).map_err(|_| Unavailability::UnreadableReply)?;
    let customer = text
        .split(is_newline)
        .filter(|line| !line.is_empty())
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|value| customer_record(&value).cloned())
        .ok_or(Unavailability::UnreadableReply)?;
    let customer = Value::Object(customer);

    let mut windows = vec![];
    if let Some(percent) = percent(customer.get("usageFourHourPercentage")) {
        let resets_at = date(customer.get("usageFourHourNextResetAt"))
            .or_else(|| date(customer.get("usageWindowNextResetAt")));
        let mut window = UsageWindow::new(
            "t3chat.four_hour",
            Kind::Other { seconds: 4 * 3_600 },
            percent / 100.,
            4 * 3_600,
            resets_at,
        );
        window.is_exhausted = percent >= 100.;
        windows.push(window);
    }
    if let Some(percent) = percent(customer.get("usageMonthPercentage")) {
        let subscription = customer.get("subscription").and_then(Value::as_object);
        let mut window = UsageWindow::new(
            "t3chat.monthly",
            Kind::Monthly,
            percent / 100.,
            30 * 86_400,
            subscription.and_then(|s| date(s.get("currentPeriodEnd"))),
        );
        window.reports_length = false;
        window.is_exhausted = percent >= 100.;
        windows.push(window);
    }
    if windows.is_empty() {
        return Err(Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan(&customer);
    Ok(usage)
}

fn is_newline(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

fn customer_record(value: &Value) -> Option<&Map<String, Value>> {
    match value {
        Value::Object(object) => {
            if object.contains_key("usageFourHourPercentage")
                || object.contains_key("usageMonthPercentage")
                || (object.contains_key("subscription") && object.contains_key("usageBand"))
            {
                return Some(object);
            }
            object.values().find_map(customer_record)
        }
        Value::Array(values) => values.iter().find_map(customer_record),
        _ => None,
    }
}

fn percent(value: Option<&Value>) -> Option<f64> {
    let n = value?.as_f64()?;
    (n.is_finite() && n >= 0.).then_some(n)
}

fn date(value: Option<&Value>) -> Option<Instant> {
    let raw = value?.as_f64()?;
    if !raw.is_finite() || raw <= 0. {
        return None;
    }
    let seconds = if raw > 10_000_000_000. {
        raw / 1_000.
    } else {
        raw
    };
    instant_from_seconds(seconds)
}

fn instant_from_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() || seconds <= 0. {
        return None;
    }
    let whole = seconds.trunc();
    if whole > i64::MAX as f64 {
        return None;
    }
    let mut secs = whole as i64;
    let mut nanos = ((seconds - whole) * 1_000_000_000.).round() as i64;
    if nanos >= 1_000_000_000 {
        nanos -= 1_000_000_000;
        secs = secs.checked_add(1)?;
    }
    if nanos < 0 {
        return None;
    }
    DateTime::<Utc>::from_timestamp(secs, u32::try_from(nanos).ok()?)
}

fn plan(customer: &Value) -> Option<String> {
    let subscription = customer.get("subscription").and_then(Value::as_object);
    let raw = subscription
        .and_then(|s| s.get("productName"))
        .and_then(Value::as_str)
        .or_else(|| customer.get("subTier").and_then(Value::as_str))?;
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let parts: Vec<String> = raw
        .split('-')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
            format!("{}{}", first.unwrap_or_default(), chars.as_str())
        })
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> AccountKey {
        AccountKey::primary(ProviderId::T3Chat)
    }

    // T3ChatTests.windows, T3ChatTests.dates
    #[test]
    fn parses_fixture_and_mixed_timestamps() {
        let body =
            include_str!("../../../../../Tests/PulseTests/Fixtures/t3-chat-customer-data.json");
        let usage = reading(
            body.as_bytes(),
            &key(),
            chrono::DateTime::from_timestamp(0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(usage.plan.as_deref(), Some("Pro"));
        assert_eq!(usage.windows.len(), 2);
        assert_eq!(usage.windows[0].kind, Kind::Other { seconds: 14_400 });
        assert_eq!(usage.windows[0].used_fraction, 0.125);
        assert_eq!(
            usage.windows[0].resets_at.unwrap().timestamp_millis(),
            1_779_366_216_920
        );
        assert_eq!(usage.windows[1].used_fraction, 0.3425);
        assert_eq!(
            usage.windows[1].resets_at.unwrap().timestamp_millis(),
            1_780_763_009_000
        );
        assert!(!usage.windows[1].reports_length);

        let json = r#"{"json":[{"usageMonthPercentage":20,"billingNextResetAt":1779366216920,"usageFourHourPercentage":1,"usageWindowNextResetAt":1779366216}]}"#;
        let usage = reading(
            json.as_bytes(),
            &key(),
            chrono::DateTime::from_timestamp(0, 0).unwrap(),
        )
        .unwrap();
        assert!(usage.windows[1].resets_at.is_none());
        assert_eq!(
            usage.windows[0].resets_at.unwrap().timestamp(),
            1_779_366_216
        );
    }

    // T3ChatTests.missingPercent, T3ChatTests.noFigures, T3ChatTests.unreadable
    #[test]
    fn missing_and_negative_percentages() {
        let json = r#"{"json":[{"subTier":"free","usageFourHourPercentage":5,"usagePeriodPercentage":65}]}"#;
        let usage = reading(
            json.as_bytes(),
            &key(),
            chrono::DateTime::from_timestamp(0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(usage.windows.len(), 1);
        assert_eq!(usage.windows[0].kind, Kind::Other { seconds: 14_400 });
        assert_eq!(usage.plan.as_deref(), Some("Free"));

        let json = r#"{"json":{"subscription":{},"usageBand":"max","usageFourHourPercentage":-4}}"#;
        assert!(matches!(
            reading(
                json.as_bytes(),
                &key(),
                chrono::DateTime::from_timestamp(0, 0).unwrap()
            ),
            Err(Unavailability::NoLimitsReported)
        ));
        for body in ["not json", r#"{"json":[1,2,3]}"#, ""] {
            assert!(matches!(
                reading(
                    body.as_bytes(),
                    &key(),
                    chrono::DateTime::from_timestamp(0, 0).unwrap()
                ),
                Err(Unavailability::UnreadableReply)
            ));
        }
    }

    // T3ChatTests.missingPercent's plan and T3ChatTests.cookies
    #[test]
    fn plan_and_profile() {
        assert_eq!(
            plan(&serde_json::json!({"subTier": "pro-max"})).as_deref(),
            Some("Pro Max")
        );
        assert_eq!(plan(&serde_json::json!({"subTier": "  "})), None);
        assert_eq!(
            plan(&serde_json::json!({"subscription": {"productName": "pro"}})).as_deref(),
            Some("Pro")
        );
        let Credential::SessionCookie { host, cookies } = META.credential else {
            panic!("expected session cookie");
        };
        assert_eq!(host, "t3.chat");
        assert_eq!(cookies, &["wos-session", "_vcrcs"]);
    }
}

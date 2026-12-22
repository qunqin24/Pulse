use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde_json::Value;

pub struct Zed;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Zed,
    display_name: "Zed",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::SessionCookie {
        host: "zed.dev",
        cookies: &["zed.session"],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "zed",
    discovery_paths: &["/Applications/Zed.app", ".config/zed"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://cloud.zed.dev/frontend/billing/usage";

fn count(value: Option<&Value>) -> Option<f64> {
    let number = value?.as_f64()?;
    (number.is_finite() && number >= 0.0).then_some(number)
}

fn prediction_limit(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Object(limited)) => count(limited.get("limited")),
        other => count(other),
    }
}

fn plan_name(raw: &str) -> Option<String> {
    let words: Vec<String> = raw
        .split(['_', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            let first = chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>())
                .unwrap_or_default();
            format!("{first}{}", chars.as_str().to_lowercase())
        })
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

fn reading(body: &[u8], account: pulse_model::AccountKey, now: Instant) -> ProviderUsage {
    let Ok(root) = serde_json::from_slice::<Value>(body) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(root_object) = root.as_object() else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(usage) = root_object.get("current_usage").and_then(Value::as_object) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let mut windows = Vec::new();
    if let Some(predictions) = usage.get("edit_predictions").and_then(Value::as_object) {
        if let (Some(used), Some(limit)) = (
            count(predictions.get("used")),
            prediction_limit(predictions.get("limit")),
        ) {
            if limit > 0.0 {
                let mut window = UsageWindow::new(
                    "zed.editPredictions",
                    Kind::Monthly,
                    used / limit,
                    30 * 86_400,
                    None,
                );
                window.scope = Some("Edit Predictions".into());
                window.reports_length = false;
                window.is_exhausted = used >= limit;
                windows.push(window);
            }
        }
    }
    if let Some(spend) = usage.get("token_spend").and_then(Value::as_object) {
        if let (Some(spent), Some(limit)) = (
            count(spend.get("spend_in_cents")),
            count(spend.get("limit_in_cents")),
        ) {
            if limit > 0.0 {
                let mut window = UsageWindow::new(
                    "zed.tokenSpend",
                    Kind::Spend,
                    spent / limit,
                    30 * 86_400,
                    None,
                );
                window.reports_length = false;
                window.is_exhausted = spent >= limit;
                windows.push(window);
            }
        }
    }
    if windows.is_empty() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = root_object
        .get("plan")
        .and_then(Value::as_str)
        .and_then(plan_name);
    usage
}

#[async_trait]
impl UsageProvider for Zed {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let mut request = Request::get(ENDPOINT);
        request.headers.insert("Cookie".into(), cookie.into());
        request
            .headers
            .insert("Accept".into(), "application/json".into());
        let reply = match ctx.env.http.send(request).await {
            Ok(reply) => reply,
            Err(_) => return ProviderUsage::unavailable(ctx.account, Unavailability::Unreachable),
        };
        match profile_http::classify(reply, Unavailability::SessionExpired) {
            Ok(data) => reading(&data, ctx.account, ctx.env.clock.now()),
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::AccountKey;

    const USAGE: &[u8] =
        include_bytes!("../../../../../Tests/PulseTests/Fixtures/zed-billing-usage.json");
    const NOW: &str = "2026-12-20T08:00:00.000Z";

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::Zed)
    }
    fn now() -> Instant {
        chrono::DateTime::parse_from_rfc3339(NOW)
            .expect("date")
            .to_utc()
    }

    // ZedTests.usage, ZedTests.limitedObject, ZedTests.overspend
    #[test]
    fn usage_windows() {
        let usage = reading(USAGE, account(), now());
        assert_eq!(usage.state, State::Live);
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Monthly, Kind::Spend]
        );
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.12, 0.25]
        );
        assert_eq!(usage.windows[0].scope.as_deref(), Some("Edit Predictions"));
        assert!(
            usage
                .windows
                .iter()
                .all(|w| !w.reports_length && w.resets_at.is_none())
        );
        assert_eq!(usage.plan.as_deref(), Some("Zed Pro"));
        assert!(!usage.has_balance);

        let json = br#"{"plan":"zed_pro_trial","current_usage":{"edit_predictions":{"used":10,"limit":{"limited":20}}}}"#;
        let usage = reading(json, account(), now());
        assert_eq!(usage.windows[0].used_fraction, 0.5);
        assert_eq!(usage.plan.as_deref(), Some("Zed Pro Trial"));

        let json = br#"{"plan":"zed_pro","current_usage":{"token_spend":{"spend_in_cents":1500,"limit_in_cents":1000}}}"#;
        let usage = reading(json, account(), now());
        assert_eq!(usage.windows[0].used_fraction, 1.5);
        assert!(usage.windows[0].is_exhausted);
    }

    // ZedTests.unlimited, ZedTests.badFigures, ZedTests.unreadable
    #[test]
    fn failures() {
        for json in [
            r#"{"plan":"zed_pro","current_usage":{"token_spend":{"spend_in_cents":250,"limit_in_cents":null},"edit_predictions":{"used":12,"limit":"unlimited"}}}"#,
            r#"{"plan":"zed_pro","current_usage":{"token_spend":{"spend_in_cents":250},"edit_predictions":{"used":12,"limit":null}}}"#,
            r#"{"current_usage":{"token_spend":{"spend_in_cents":-1,"limit_in_cents":1000},"edit_predictions":{"used":true,"limit":100}}}"#,
            r#"{"current_usage":{"token_spend":{"spend_in_cents":250,"limit_in_cents":-1},"edit_predictions":{"used":12,"limit":0}}}"#,
        ] {
            let usage = reading(json.as_bytes(), account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::NoLimitsReported
                }
            );
        }
        for json in ["{}", "[]", "<html>login</html>", r#"{"current_usage":[]}"#] {
            let usage = reading(json.as_bytes(), account(), now());
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }
}

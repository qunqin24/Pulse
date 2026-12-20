use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use serde::Deserialize;

pub struct DevPass;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::DevPass,
    display_name: "DevPass",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "devpass",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[derive(Deserialize)]
struct Reply {
    data: Option<Key>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Key {
    usage: Option<String>,
    limit: Option<String>,
    dev_plan: Option<String>,
    dev_plan_credits_used: Option<String>,
    dev_plan_credits_limit: Option<String>,
    dev_plan_premium_credits_used: Option<String>,
    dev_plan_premium_weekly_limit: Option<String>,
    dev_plan_premium_week_resets_at: Option<String>,
}

#[async_trait]
impl UsageProvider for DevPass {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let request = profile_http::bearer("https://api.llmgateway.io/v1/key", key);
        let reply = match ctx.env.http.send(request).await {
            Ok(reply) => reply,
            Err(_) => return ProviderUsage::unavailable(ctx.account, Unavailability::Unreachable),
        };
        let body = match profile_http::classify(reply, Unavailability::ApiKeyRefused) {
            Ok(body) => body,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        match parse(&body) {
            Ok(reading) => {
                let mut usage =
                    ProviderUsage::new(ctx.account, State::Live, Some(ctx.env.clock.now()));
                usage.windows = reading.windows;
                usage.plan = reading.plan;
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

struct Reading {
    windows: Vec<UsageWindow>,
    plan: Option<String>,
}
const PLANS: [&str; 4] = ["none", "lite", "pro", "max"];

fn is_space(c: char) -> bool {
    // CharacterSet.whitespaces is the Zs category plus the tab.
    c == '\t'
        || (c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
            ))
}
fn amount(text: Option<&str>) -> Option<f64> {
    let text = text?;
    let value = text.trim_matches(is_space).parse::<f64>().ok()?;
    (value.is_finite() && value >= 0.0).then_some(value)
}
fn date(text: Option<&str>) -> Option<DateTime<Utc>> {
    let text = text?;
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}
fn window(
    id: &str,
    kind: Kind,
    used: Option<&str>,
    limit: Option<&str>,
    seconds: i64,
    reports_length: bool,
    resets_at: Option<DateTime<Utc>>,
) -> Option<UsageWindow> {
    let used = amount(used)?;
    let limit = amount(limit)?;
    if limit <= 0.0 {
        return None;
    }
    let fraction = used / limit;
    let mut window = UsageWindow::new(id, kind, fraction, seconds, resets_at);
    window.reports_length = reports_length;
    window.is_exhausted = fraction >= 1.0;
    Some(window)
}
fn parse(data: &[u8]) -> Result<Reading, Unavailability> {
    use Unavailability::*;
    let reply: Reply = serde_json::from_slice(data).map_err(|_| UnreadableReply)?;
    let key = reply.data.ok_or(UnreadableReply)?;
    let plan = key
        .dev_plan
        .as_deref()
        .filter(|plan| PLANS.contains(plan))
        .ok_or(UnreadableReply)?;
    let mut windows = vec![];
    if plan != "none" {
        // Seven days from the first premium request — a stated length.
        if let Some(window) = window(
            "devpass.premium_weekly",
            Kind::Weekly,
            key.dev_plan_premium_credits_used.as_deref(),
            key.dev_plan_premium_weekly_limit.as_deref(),
            7 * 86_400,
            true,
            date(key.dev_plan_premium_week_resets_at.as_deref()),
        ) {
            windows.push(window);
        }
        // The billing cycle's credits: no end is reported, so no reset is inferred.
        if let Some(window) = window(
            "devpass.cycle",
            Kind::Credits,
            key.dev_plan_credits_used.as_deref(),
            key.dev_plan_credits_limit.as_deref(),
            30 * 86_400,
            false,
            None,
        ) {
            windows.push(window);
        }
    }
    // The key's own spending limit, against everything it has ever spent.
    if let Some(window) = window(
        "devpass.key_limit",
        Kind::Spend,
        key.usage.as_deref(),
        key.limit.as_deref(),
        365 * 86_400,
        false,
        None,
    ) {
        windows.push(window);
    }
    if windows.is_empty() {
        return Err(if plan == "none" {
            NoPlan
        } else {
            NoLimitsReported
        });
    }
    let plan = (plan != "none").then(|| {
        let mut chars = plan.chars();
        let first = chars
            .next()
            .map(|c| c.to_uppercase().collect::<String>())
            .unwrap_or_default();
        format!("{first}{}", chars.as_str())
    });
    Ok(Reading { windows, plan })
}

#[cfg(test)]
mod tests {
    use super::*;

    // DevPassTests.allowances
    #[test]
    fn allowances() {
        let reading = parse(include_bytes!(
            "../../../../../Tests/PulseTests/Fixtures/devpass-key.json"
        ))
        .unwrap();
        assert_eq!(reading.plan, Some("Pro".into()));
        assert_eq!(
            reading.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [Kind::Weekly, Kind::Credits]
        );
        assert!((reading.windows[0].used_fraction - 5.0 / 35.55).abs() < 0.000_001);
        assert!((reading.windows[1].used_fraction - 25.0 / 237.0).abs() < 0.000_001);
        assert!(reading.windows[0].reports_length);
        assert_eq!(
            reading.windows[0].resets_at,
            date(Some("2026-10-01T12:00:00.000Z"))
        );
        assert!(!reading.windows[1].reports_length);
        assert_eq!(reading.windows[1].resets_at, None);
    }

    // DevPassTests.keyLimit
    #[test]
    fn key_limit() {
        let reading = parse(br#"{"data":{"devPlan":"none","usage":"12.5","limit":"50"}}"#).unwrap();
        assert_eq!(
            reading.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [Kind::Spend]
        );
        assert_eq!(reading.windows[0].used_fraction, 0.25);
        assert_eq!(reading.windows[0].resets_at, None);
        assert_eq!(reading.plan, None);
    }

    // DevPassTests.payAsYouGo
    #[test]
    fn pay_as_you_go() {
        assert!(matches!(
            parse(br#"{"data":{"devPlan":"none","usage":"31.42","limit":null}}"#),
            Err(Unavailability::NoPlan)
        ));
    }

    // DevPassTests.noFigures
    #[test]
    fn no_figures() {
        let json = r#"{"data":{"devPlan":"lite","usage":"1","limit":null,
         "devPlanCreditsUsed":"-4","devPlanCreditsLimit":"100",
         "devPlanPremiumCreditsUsed":"0.00","devPlanPremiumWeeklyLimit":"0","devPlanPremiumWeekResetsAt":null}}"#;
        assert!(matches!(
            parse(json.as_bytes()),
            Err(Unavailability::NoLimitsReported)
        ));
    }

    // DevPassTests.unreadable(json:)
    #[test]
    fn unreadable() {
        for json in [
            r#"{"data":{"devPlan":"enterprise"}}"#,
            r#"{"data":{}}"#,
            r#"{"devPlan":"pro"}"#,
            "not json",
        ] {
            assert!(matches!(
                parse(json.as_bytes()),
                Err(Unavailability::UnreadableReply)
            ));
        }
    }
}

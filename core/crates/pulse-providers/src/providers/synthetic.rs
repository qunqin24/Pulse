use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use serde::Deserialize;

pub struct Synthetic;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Synthetic,
    display_name: "Synthetic",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "synthetic",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://api.synthetic.new/v2/quotas";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reply {
    rolling_five_hour_limit: Option<Slot>,
    weekly_token_limit: Option<Slot>,
    search: Option<Search>,
    plan: Option<String>,
    data: Option<Slots>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Slots {
    rolling_five_hour_limit: Option<Slot>,
    weekly_token_limit: Option<Slot>,
    search: Option<Search>,
    plan: Option<String>,
}

#[derive(Deserialize)]
struct Search {
    hourly: Option<Slot>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Slot {
    percent_remaining: Option<f64>,
    max: Option<f64>,
    remaining: Option<f64>,
    limit: Option<f64>,
    requests: Option<f64>,
    max_credits: Option<String>,
    remaining_credits: Option<String>,
    limited: Option<bool>,
    renews_at: Option<String>,
}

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

fn fraction(used: Option<f64>, remaining: Option<f64>, limit: Option<f64>) -> Option<f64> {
    let limit = limit.filter(|value| value.is_finite() && *value > 0.0)?;
    if let Some(used) = used.filter(|value| value.is_finite() && *value >= 0.0) {
        return Some(used / limit);
    }
    if let Some(remaining) = remaining.filter(|value| value.is_finite() && *value >= 0.0) {
        return Some((limit - remaining).max(0.0) / limit);
    }
    None
}

fn dollars(text: Option<&str>) -> Option<f64> {
    let text = text?;
    let cleaned = trim_spaces(text).replace(['$', ','], "");
    let value = cleaned.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

fn weekly_fraction(slot: &Slot) -> Option<f64> {
    if let Some(left) = slot
        .percent_remaining
        .filter(|value| value.is_finite() && (0.0..=100.0).contains(value))
    {
        return Some((100.0 - left) / 100.0);
    }
    fraction(
        None,
        dollars(slot.remaining_credits.as_deref()),
        dollars(slot.max_credits.as_deref()),
    )
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(body) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let root_used = reply.rolling_five_hour_limit.is_some()
        || reply.weekly_token_limit.is_some()
        || reply
            .search
            .as_ref()
            .and_then(|search| search.hourly.as_ref())
            .is_some();
    let root_plan = reply.plan;
    let slots = if root_used {
        Slots {
            rolling_five_hour_limit: reply.rolling_five_hour_limit,
            weekly_token_limit: reply.weekly_token_limit,
            search: reply.search,
            plan: root_plan,
        }
    } else {
        reply.data.unwrap_or(Slots {
            rolling_five_hour_limit: None,
            weekly_token_limit: None,
            search: None,
            plan: root_plan,
        })
    };
    let mut windows = Vec::new();
    if let Some(slot) = &slots.rolling_five_hour_limit {
        if let Some(used) = fraction(None, slot.remaining, slot.max) {
            let mut window =
                UsageWindow::new("synthetic.five_hour", Kind::FiveHour, used, 5 * 3600, None);
            window.is_exhausted = slot.limited == Some(true) || used >= 1.0;
            windows.push(window);
        }
    }
    if let Some(slot) = &slots.weekly_token_limit {
        if let Some(used) = weekly_fraction(slot) {
            let mut window =
                UsageWindow::new("synthetic.weekly", Kind::Weekly, used, 7 * 86_400, None);
            window.is_exhausted = slot.limited == Some(true) || used >= 1.0;
            windows.push(window);
        }
    }
    if let Some(slot) = slots
        .search
        .as_ref()
        .and_then(|search| search.hourly.as_ref())
    {
        if let Some(used) = fraction(slot.requests, slot.remaining, slot.limit) {
            let mut window = UsageWindow::new(
                "synthetic.search_hourly",
                Kind::Other { seconds: 3600 },
                used,
                3600,
                parse_date(slot.renews_at.as_deref()),
            );
            window.scope = Some("Search".into());
            window.is_exhausted = slot.limited == Some(true) || used >= 1.0;
            windows.push(window);
        }
    }
    if windows.is_empty() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    windows.sort_by_key(|window| window.window_seconds);
    let plan = slots
        .plan
        .as_deref()
        .map(str::trim)
        .filter(|plan| !plan.is_empty())
        .map(str::to_owned);
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    usage
}

#[async_trait]
impl UsageProvider for Synthetic {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let result = ctx
            .env
            .http
            .send(profile_http::bearer(ENDPOINT, key))
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused));
        match result {
            Ok(body) => reading(&body, ctx.account, ctx.env.clock.now()),
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> AccountKey {
        AccountKey::primary(ProviderId::Synthetic)
    }

    fn at(seconds: i64) -> Instant {
        chrono::DateTime::from_timestamp(1_800_000_000 + seconds, 0)
            .unwrap_or_else(|| chrono::DateTime::from_timestamp(0, 0).unwrap_or_default())
    }

    // SyntheticTests.lanes, SyntheticTests.ticksAreNotResets
    #[test]
    fn lanes() {
        let body = br#"{"plan":"Starter","weeklyTokenLimit":{"nextRegenAt":"2026-04-17T05:19:30.000Z","percentRemaining":98,"maxCredits":"$36.00","remainingCredits":"$35.30","nextRegenCredits":"$0.72"},"rollingFiveHourLimit":{"nextTickAt":"2026-04-17T03:44:11.000Z","tickPercent":0.05,"remaining":600,"max":750,"limited":false},"search":{"hourly":{"limit":250,"requests":2,"renewsAt":"2026-04-17T04:30:01.494Z"}}}"#;
        let usage = reading(body, key(), at(0));
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("Starter"));
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Other { seconds: 3600 }, Kind::FiveHour, Kind::Weekly]
        );
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.008, 0.2, 0.02]
        );
        assert_eq!(usage.windows[0].scope.as_deref(), Some("Search"));
        assert_eq!(
            usage.windows[0].resets_at,
            parse_date(Some("2026-04-17T04:30:01.494Z"))
        );
        assert!(
            usage
                .windows
                .iter()
                .filter(|w| w.kind == Kind::FiveHour || w.kind == Kind::Weekly)
                .all(|w| w.resets_at.is_none())
        );
    }

    // SyntheticTests.wrappedAndDollars
    #[test]
    fn wrapped_and_dollars() {
        let body =
            br#"{"data":{"weeklyTokenLimit":{"maxCredits":"$36.00","remainingCredits":"$27.00"}}}"#;
        let usage = reading(body, key(), at(0));
        assert_eq!(
            usage.windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Weekly]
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

    // SyntheticTests.limited
    #[test]
    fn limited() {
        let body = br#"{"rollingFiveHourLimit":{"remaining":700,"max":750,"limited":true}}"#;
        let usage = reading(body, key(), at(0));
        assert_eq!(usage.windows.first().map(|w| w.is_exhausted), Some(true));
    }

    // SyntheticTests.unreadable
    #[test]
    fn unreadable() {
        for body in [&b"not json"[..], &b"[1,2]"[..]] {
            assert_eq!(
                reading(body, key(), at(0)).state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }

    // SyntheticTests.noFigures
    #[test]
    fn no_figures() {
        let body = br#"{"rollingFiveHourLimit":{"remaining":-5,"max":750},"weeklyTokenLimit":{"percentRemaining":140},"search":{"hourly":{"limit":0,"requests":2}},"quotas":[{"name":"Monthly","limit":1000,"used":250}]}"#;
        assert_eq!(
            reading(body, key(), at(0)).state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }
}

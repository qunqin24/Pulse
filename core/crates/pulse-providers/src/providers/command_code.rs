use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    CreditAmount, Estimate, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use serde::{
    Deserialize, Deserializer,
    de::{DeserializeOwned, Error as _},
};
use serde_json::Value;
use std::collections::HashMap;
use url::Url;

pub struct CommandCode;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::CommandCode,
    display_name: "Command Code",
    billing: Billing::Subscription,
    icon_resource: "commandcode",
    credential: Credential::ApiKey { optional: true },
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::ApiKey,
        UsageSource::SavedLogin,
    ],
    sites: &[],
    setup_slug: "command-code",
    discovery_paths: &[".commandcode/auth.json"],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};
const HOST: &str = "api.commandcode.ai";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Whoami {
    org: Option<Org>,
    org_limits: Option<Vec<SpendLimit>>,
}
#[derive(Deserialize)]
struct Org {
    id: Option<String>,
    #[allow(dead_code)]
    login: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpendLimit {
    scope: Option<String>,
    model: Option<String>,
    model_label: Option<String>,
    spent: Option<f64>,
    limit: Option<f64>,
    exceeded: Option<bool>,
    reset_interval: Option<String>,
    reset_at: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreditsReply {
    credits: Option<Credits>,
    window_limits: Option<WindowLimits>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Credits {
    plan_id: Option<String>,
    monthly_credits: Option<f64>,
    purchased_credits: Option<f64>,
    free_credits: Option<f64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WindowLimits {
    limited: Option<bool>,
    five_hour: Option<Window>,
    weekly: Option<Window>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Window {
    used: Option<f64>,
    cap: Option<f64>,
    reset_at: Option<f64>,
}
#[derive(Deserialize)]
struct SubscriptionReply {
    data: Option<Subscription>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Subscription {
    plan_id: Option<String>,
    status: Option<String>,
    current_period_start: Option<Stamp>,
    current_period_end: Option<Stamp>,
}
#[derive(Clone)]
struct Stamp {
    query: String,
    date: Option<DateTime<Utc>>,
}
impl<'de> Deserialize<'de> for Stamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::String(text) => {
                let date = parse_date(&text);
                Ok(Self { query: text, date })
            }
            Value::Number(number) => {
                let number = number
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| D::Error::custom("stamp"))?;
                let seconds = if number.abs() > 100_000_000_000. {
                    number / 1_000.
                } else {
                    number
                };
                let date = from_epoch(seconds);
                let whole = number == number.round() && number.abs() < 9e18;
                let query = if whole {
                    format!("{}", number as i64)
                } else {
                    format!("{number}")
                };
                Ok(Self { query, date })
            }
            _ => Err(D::Error::custom("stamp")),
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SummaryReply {
    total_cost: Option<f64>,
    #[allow(dead_code)]
    total_count: Option<f64>,
}

struct Reading {
    whoami: Option<Whoami>,
    credits: Option<CreditsReply>,
    subscription: Option<SubscriptionReply>,
    summary: Option<SummaryReply>,
}

fn whitespace(c: char) -> bool {
    c == '\t'
        || matches!(
            c as u32,
            0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
        )
}

fn parse_date(text: &str) -> Option<DateTime<Utc>> {
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.to_utc())
}

fn from_epoch(seconds: f64) -> Option<DateTime<Utc>> {
    if !seconds.is_finite() {
        return None;
    }
    let whole_seconds = seconds.trunc();
    if whole_seconds < i64::MIN as f64 || whole_seconds > i64::MAX as f64 {
        return None;
    }
    let mut whole = whole_seconds as i64;
    let mut nanos = ((seconds - whole_seconds) * 1_000_000_000.).round() as i64;
    if nanos < 0 {
        whole -= 1;
        nanos += 1_000_000_000;
    }
    if nanos >= 1_000_000_000 {
        whole += 1;
        nanos -= 1_000_000_000;
    }
    DateTime::from_timestamp(whole, nanos as u32)
}

fn monthly_credits(plan: Option<&str>) -> Option<f64> {
    let plan = plan?;
    match plan.to_lowercase().replace('_', "-").as_str() {
        "individual-go" => Some(10.),
        "individual-provider" => Some(15.),
        "individual-pro" => Some(30.),
        "individual-pro-v1" => Some(80.),
        "teams-pro" => Some(40.),
        "individual-goat" => Some(70.),
        "individual-max" => Some(150.),
        "individual-ultra" => Some(300.),
        _ => None,
    }
}

fn plan_name(id: Option<&str>) -> Option<String> {
    let id = id.filter(|text| !text.is_empty())?;
    let parts: Vec<String> = id
        .split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            let first = chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>())
                .unwrap_or_default();
            format!("{first}{}", chars.as_str().to_lowercase())
        })
        .collect();
    Some(parts.join(" "))
}

fn interval(name: Option<&str>) -> (i64, bool) {
    match name {
        Some("daily") => (86_400, true),
        Some("weekly") => (7 * 86_400, true),
        Some("monthly") => (30 * 86_400, false),
        _ => (365 * 86_400, false),
    }
}

fn raw_plan_id(reading: &Reading) -> Option<&str> {
    if let Some(id) = reading
        .subscription
        .as_ref()
        .and_then(|reply| reply.data.as_ref())
        .and_then(|data| data.plan_id.as_deref())
    {
        return Some(id);
    }
    reading
        .credits
        .as_ref()
        .and_then(|reply| reply.credits.as_ref())
        .and_then(|credits| credits.plan_id.as_deref())
}

fn plan_id(reading: &Reading) -> Option<&str> {
    raw_plan_id(reading).filter(|id| !id.is_empty())
}

fn is_on_a_plan(reading: &Reading) -> bool {
    let Some(subscription) = reading.subscription.as_ref() else {
        return plan_id(reading).is_some();
    };
    let Some(plan) = subscription.data.as_ref() else {
        return false;
    };
    let Some(status) = plan.status.as_deref() else {
        return true;
    };
    status.to_lowercase() == "active"
}

fn rolling_window(
    window: Option<&Window>,
    id: &str,
    kind: Kind,
    seconds: i64,
) -> Option<UsageWindow> {
    let window = window?;
    let cap = window.cap.filter(|cap| *cap > 0.)?;
    let used = window.used?;
    let mut entry = UsageWindow::new(
        id,
        kind,
        (used / cap).clamp(0., 1.),
        seconds,
        window.reset_at.and_then(|at| from_epoch(at / 1_000.)),
    );
    entry.is_exhausted = used >= cap;
    Some(entry)
}

fn rolling_windows(reply: Option<&CreditsReply>) -> Vec<UsageWindow> {
    let Some(limits) = reply.and_then(|reply| reply.window_limits.as_ref()) else {
        return vec![];
    };
    if limits.limited != Some(true) {
        return vec![];
    }
    [
        rolling_window(
            limits.five_hour.as_ref(),
            "five-hour",
            Kind::FiveHour,
            5 * 3_600,
        ),
        rolling_window(limits.weekly.as_ref(), "weekly", Kind::Weekly, 7 * 86_400),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn org_windows(whoami: Option<&Whoami>) -> Vec<UsageWindow> {
    let mut seen: HashMap<String, u32> = HashMap::new();
    let Some(limits) = whoami.and_then(|whoami| whoami.org_limits.as_ref()) else {
        return vec![];
    };
    let mut windows = vec![];
    for limit in limits {
        let Some(ceiling) = limit.limit.filter(|ceiling| *ceiling > 0.) else {
            continue;
        };
        let Some(spent) = limit.spent else {
            continue;
        };
        let named = limit
            .model_label
            .as_deref()
            .or(limit.model.as_deref())
            .map(|name| name.trim_matches(whitespace))
            .filter(|name| !name.is_empty());
        let scope = if limit.scope.as_deref() == Some("model") {
            named.map(str::to_owned)
        } else {
            None
        };
        let (seconds, stated) = interval(limit.reset_interval.as_deref());
        let mut identity_parts = vec![limit.scope.as_deref().unwrap_or("org")];
        if let Some(model) = limit.model.as_deref() {
            identity_parts.push(model);
        }
        if let Some(reset) = limit.reset_interval.as_deref() {
            identity_parts.push(reset);
        }
        let identity = identity_parts.join(".");
        let occurrence = seen.get(&identity).copied().unwrap_or(0);
        seen.insert(identity.clone(), occurrence + 1);
        let id = if occurrence == 0 {
            format!("org.{identity}")
        } else {
            format!("org.{identity}.{occurrence}")
        };
        let mut entry = UsageWindow::new(
            id,
            Kind::Spend,
            (spent / ceiling).clamp(0., 1.),
            seconds,
            limit.reset_at.as_deref().and_then(parse_date),
        );
        entry.scope = scope;
        entry.reports_length = stated;
        entry.is_exhausted = limit.exceeded == Some(true);
        windows.push(entry);
    }
    windows
}

fn billing_period(reading: &Reading) -> (Option<DateTime<Utc>>, Option<i64>) {
    let Some(period) = reading
        .subscription
        .as_ref()
        .and_then(|reply| reply.data.as_ref())
    else {
        return (None, None);
    };
    let start = period.current_period_start.as_ref().and_then(|s| s.date);
    let end = period.current_period_end.as_ref().and_then(|s| s.date);
    let seconds = start
        .zip(end)
        .map(|(start, end)| end.signed_duration_since(start).as_seconds_f64())
        .filter(|seconds| *seconds > 0.)
        .map(|seconds| seconds as i64);
    (end, seconds)
}

fn plan_window(reading: &Reading, credits: &Credits) -> Option<UsageWindow> {
    let grant = monthly_credits(plan_id(reading)).filter(|grant| *grant > 0.)?;
    let reported = credits.monthly_credits?;
    let remaining = reported.max(0.).min(grant);
    let (end, seconds) = billing_period(reading);
    let mut entry = UsageWindow::new(
        "monthly",
        Kind::Monthly,
        (grant - remaining) / grant,
        seconds.unwrap_or(30 * 86_400),
        end,
    );
    entry.reports_length = seconds.is_some();
    entry.estimate = Some(Estimate::PlanPrice);
    entry.is_exhausted = reported <= 0.;
    Some(entry)
}

fn pool_window(reading: &Reading, credits: &Credits) -> Option<UsageWindow> {
    let pots = [
        credits.monthly_credits,
        credits.purchased_credits,
        credits.free_credits,
    ];
    if pots.iter().all(Option::is_none) {
        return None;
    }
    let reported_spend = reading
        .summary
        .as_ref()
        .and_then(|summary| summary.total_cost)?;
    let remaining = pots.iter().flatten().fold(0., |sum, pot| sum + pot.max(0.));
    let spent = reported_spend.max(0.);
    let pool = remaining + spent;
    if pool <= 0. {
        return None;
    }
    let (end, seconds) = billing_period(reading);
    let mut entry = UsageWindow::new(
        "credits",
        Kind::Spend,
        (spent / pool).clamp(0., 1.),
        seconds.unwrap_or(30 * 86_400),
        end,
    );
    entry.reports_length = seconds.is_some();
    entry.is_exhausted = remaining <= 0.;
    Some(entry)
}

fn credit_window(reading: &Reading) -> Option<UsageWindow> {
    let credits = reading.credits.as_ref()?.credits.as_ref()?;
    if is_on_a_plan(reading) {
        plan_window(reading, credits)
    } else {
        pool_window(reading, credits)
    }
}

fn windows(reading: &Reading) -> Vec<UsageWindow> {
    let mut built = rolling_windows(reading.credits.as_ref());
    built.extend(org_windows(reading.whoami.as_ref()));
    built.extend(credit_window(reading));
    let mut indexed: Vec<(usize, UsageWindow)> = built.into_iter().enumerate().collect();
    indexed.sort_by_key(|(index, window)| (window.window_seconds, *index));
    indexed.into_iter().map(|(_, window)| window).collect()
}

fn remaining(reply: Option<&CreditsReply>) -> Option<CreditAmount> {
    let credits = reply?.credits.as_ref()?;
    let pots = [
        credits.monthly_credits,
        credits.purchased_credits,
        credits.free_credits,
    ];
    if pots.iter().all(Option::is_none) {
        return None;
    }
    let amount = pots.iter().flatten().fold(0., |sum, pot| sum + pot.max(0.));
    Some(CreditAmount {
        amount,
        currency: "USD".into(),
    })
}

async fn get<T: DeserializeOwned>(
    ctx: &FetchContext<'_>,
    path: &str,
    items: &[(&str, String)],
    key: &str,
) -> Result<T, Unavailability> {
    let mut url = Url::parse(&format!("https://{HOST}{path}"))
        .map_err(|_| Unavailability::UnreadableReply)?;
    if !items.is_empty() {
        let mut query = url.query_pairs_mut();
        for (name, value) in items {
            query.append_pair(name, value);
        }
    }
    let mut request = pulse_platform::Request::get(url.to_string());
    request
        .headers
        .insert("Authorization".into(), format!("Bearer {key}"));
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    let reply = ctx.env.http.send(request).await?;
    match reply.status {
        200 => (),
        401 | 403 => return Err(Unavailability::ApiKeyRefused),
        429 => return Err(Unavailability::RateLimited),
        _ => return Err(Unavailability::ServerError),
    }
    serde_json::from_slice(&reply.body).map_err(|_| Unavailability::UnreadableReply)
}

fn org_items(org: Option<&str>) -> Vec<(&'static str, String)> {
    org.map(|id| vec![("orgId", id.to_owned())])
        .unwrap_or_default()
}

fn stored_key(ctx: &FetchContext<'_>) -> Option<String> {
    let path = ctx.env.paths.home().join(".commandcode").join("auth.json");
    let data = ctx.env.files.read(&path)?;
    let value: Value = serde_json::from_slice(&data).ok()?;
    let root = value.as_object()?;
    let key = root.get("apiKey")?.as_str()?;
    (!key.is_empty()).then(|| key.to_owned())
}

#[async_trait]
impl UsageProvider for CommandCode {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let entered = ctx
            .credential
            .as_deref()
            .filter(|key| !key.is_empty())
            .map(str::to_owned);
        let key = match ctx.source {
            UsageSource::ApiKey => entered,
            UsageSource::SavedLogin => stored_key(&ctx),
            _ => entered.or_else(|| stored_key(&ctx)),
        };
        let Some(key) = key else {
            let reason = if ctx.source == UsageSource::SavedLogin {
                Unavailability::LocalLoginMissing
            } else {
                Unavailability::ApiKeyMissing
            };
            return ProviderUsage::unavailable(ctx.account, reason);
        };
        let whoami: Whoami = match get(&ctx, "/alpha/whoami", &[("limits", "1".into())], &key).await
        {
            Ok(value) => value,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let org = whoami
            .org
            .as_ref()
            .and_then(|org| org.id.as_deref())
            .map(str::to_owned);
        let credits_result: Result<CreditsReply, Unavailability> = get(
            &ctx,
            "/alpha/billing/credits",
            &org_items(org.as_deref()),
            &key,
        )
        .await;
        let subscription_result: Result<SubscriptionReply, Unavailability> = get(
            &ctx,
            "/alpha/billing/subscriptions",
            &org_items(org.as_deref()),
            &key,
        )
        .await;
        let credits = match credits_result {
            Ok(value) => value,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let subscription = subscription_result.ok();
        let mut summary_items = org_items(org.as_deref());
        if let Some(since) = subscription
            .as_ref()
            .and_then(|reply| reply.data.as_ref())
            .and_then(|data| data.current_period_start.as_ref())
            .map(|stamp| stamp.query.as_str())
        {
            summary_items.push(("since", since.to_owned()));
        }
        let summary = get::<SummaryReply>(&ctx, "/alpha/usage/summary", &summary_items, &key)
            .await
            .ok();
        let reading = Reading {
            whoami: Some(whoami),
            credits: Some(credits),
            subscription,
            summary,
        };
        let windows = windows(&reading);
        if windows.is_empty() {
            return ProviderUsage::unavailable(ctx.account, Unavailability::NoLimitsReported);
        }
        let plan = plan_name(raw_plan_id(&reading));
        let remaining = remaining(reading.credits.as_ref());
        let mut usage = ProviderUsage::new(ctx.account, State::Live, Some(ctx.env.clock.now()));
        usage.windows = windows;
        usage.plan = plan;
        usage.has_balance = remaining.is_some();
        usage.credit_remaining = remaining;
        usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOAMI: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/command-code-whoami.json");
    const CREDITS: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/command-code-credits.json");
    const CREDITS_NO_PLAN: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/command-code-credits-no-plan.json");
    const SUBSCRIPTIONS: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/command-code-subscriptions.json");
    const LAPSED: &str = include_str!(
        "../../../../../Tests/PulseTests/Fixtures/command-code-subscriptions-lapsed.json"
    );
    const UNKNOWN_PLAN: &str = include_str!(
        "../../../../../Tests/PulseTests/Fixtures/command-code-subscriptions-unknown-plan.json"
    );
    const SUMMARY: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/command-code-summary.json");
    const UNLIMITED: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/command-code-unlimited.json");

    fn decode<T: DeserializeOwned>(text: &str) -> T {
        serde_json::from_str(text).unwrap()
    }

    fn reading(
        whoami: Option<&str>,
        credits: Option<&str>,
        subscription: Option<&str>,
        summary: Option<&str>,
    ) -> Reading {
        Reading {
            whoami: whoami.map(decode),
            credits: credits.map(decode),
            subscription: subscription.map(decode),
            summary: summary.map(decode),
        }
    }

    fn default_reading() -> Reading {
        reading(
            Some(WHOAMI),
            Some(CREDITS),
            Some(SUBSCRIPTIONS),
            Some(SUMMARY),
        )
    }

    fn all_windows() -> Vec<UsageWindow> {
        windows(&default_reading())
    }

    fn never_on_a_plan() -> Vec<UsageWindow> {
        windows(&reading(
            Some(WHOAMI),
            Some(CREDITS_NO_PLAN),
            None,
            Some(SUMMARY),
        ))
    }

    fn off_plan() -> Vec<UsageWindow> {
        windows(&reading(
            Some(WHOAMI),
            Some(CREDITS),
            Some(LAPSED),
            Some(SUMMARY),
        ))
    }

    // CommandCodeParsingTests.windowsAreOrderedShortestFirst
    #[test]
    fn windows_are_ordered_shortest_first() {
        let windows = all_windows();
        let ids: Vec<&str> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "five-hour",
                "org.model.anthropic/claude-opus-5.daily",
                "weekly",
                "org.model.moonshotai/Kimi-K3.weekly",
                "org.org.monthly",
                "monthly",
            ]
        );
        let mut sorted: Vec<i64> = windows.iter().map(|w| w.window_seconds).collect();
        sorted.sort();
        let seconds: Vec<i64> = windows.iter().map(|w| w.window_seconds).collect();
        assert_eq!(seconds, sorted);
    }

    // CommandCodeParsingTests.tiesDoNotShuffleBetweenRefreshes
    #[test]
    fn ties_do_not_shuffle() {
        let first: Vec<String> = all_windows().into_iter().map(|w| w.id).collect();
        for _ in 0..8 {
            let next: Vec<String> = all_windows().into_iter().map(|w| w.id).collect();
            assert_eq!(next, first);
        }
    }

    // CommandCodeParsingTests.idsStayUniqueWithinOneReading
    #[test]
    fn ids_stay_unique() {
        let ids: Vec<String> = all_windows().into_iter().map(|w| w.id).collect();
        let unique: std::collections::HashSet<&String> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
    }

    // CommandCodeParsingTests.anActivePlanIsMeasuredAgainstItsGrant
    #[test]
    fn active_plan_is_measured_against_its_grant() {
        let windows = all_windows();
        let monthly = windows.iter().find(|w| w.id == "monthly").unwrap();
        assert!((monthly.used_fraction - 17.5 / 30.).abs() < 0.000_001);
        assert_eq!(monthly.kind, Kind::Monthly);
        assert!(!monthly.is_exhausted);
        assert_eq!(monthly.estimate, Some(Estimate::PlanPrice));
        assert_eq!(monthly.scope, None);
        assert!(!windows.iter().any(|w| w.id == "credits"));
    }

    // CommandCodeParsingTests.anUnknownPlanDrawsNothing
    #[test]
    fn unknown_plan_draws_nothing() {
        let windows = windows(&reading(
            Some(WHOAMI),
            Some(CREDITS),
            Some(UNKNOWN_PLAN),
            Some(SUMMARY),
        ));
        assert!(!windows.iter().any(|w| w.id == "monthly"));
        assert!(!windows.iter().any(|w| w.id == "credits"));
        assert!(windows.iter().any(|w| w.id == "five-hour"));
        assert!(windows.iter().any(|w| w.id == "weekly"));
    }

    // CommandCodeParsingTests.aFailedSubscriptionLookupStillKnowsThePlan
    #[test]
    fn failed_subscription_still_knows_the_plan() {
        let windows = windows(&reading(Some(WHOAMI), Some(CREDITS), None, Some(SUMMARY)));
        let monthly = windows.iter().find(|w| w.id == "monthly").unwrap();
        assert!((monthly.used_fraction - 17.5 / 30.).abs() < 0.000_001);
        assert!(!monthly.reports_length);
        assert!(!windows.iter().any(|w| w.id == "credits"));
    }

    // CommandCodeParsingTests.aSpentGrantIsSpent
    #[test]
    fn spent_grant_is_spent() {
        let windows = windows(&reading(None, Some(UNLIMITED), None, None));
        let monthly = windows.iter().find(|w| w.id == "monthly").unwrap();
        assert_eq!(monthly.used_fraction, 1.);
        assert!(monthly.is_exhausted);
    }

    // CommandCodeParsingTests.creditPoolIsTheAccountsOwnArithmetic
    #[test]
    fn credit_pool_is_the_accounts_own_arithmetic() {
        let windows = off_plan();
        let credits = windows.iter().find(|w| w.id == "credits").unwrap();
        assert!((credits.used_fraction - 13. / 30.).abs() < 0.000_001);
        assert!(!credits.is_exhausted);
        assert_eq!(credits.kind, Kind::Spend);
    }

    // CommandCodeParsingTests.periodLengthOnlyWhenBothEndsAreGiven
    #[test]
    fn period_length_only_when_both_ends_are_given() {
        let stated = off_plan();
        let credits = stated.iter().find(|w| w.id == "credits").unwrap();
        assert!(credits.reports_length);
        assert_eq!(credits.window_seconds, 30 * 86_400);
        let never = never_on_a_plan();
        let pool = never.iter().find(|w| w.id == "credits").unwrap();
        assert!(!pool.reports_length);
    }

    // CommandCodeParsingTests.withoutASummaryThereIsNoPool
    #[test]
    fn without_a_summary_there_is_no_pool() {
        let windows = windows(&reading(Some(WHOAMI), Some(CREDITS), Some(LAPSED), None));
        assert!(!windows.iter().any(|w| w.id == "credits"));
        assert!(windows.iter().any(|w| w.id == "five-hour"));
        assert!(windows.iter().any(|w| w.id == "weekly"));
    }

    // CommandCodeParsingTests.absentCreditsAreNotAnEmptyWallet
    #[test]
    fn absent_credits_are_not_an_empty_wallet() {
        let credits = decode::<CreditsReply>(r#"{"success":true,"credits":{}}"#);
        let reading = Reading {
            whoami: None,
            credits: Some(credits),
            subscription: None,
            summary: Some(decode(SUMMARY)),
        };
        assert!(windows(&reading).is_empty());
    }

    // CommandCodeParsingTests.anEmptyAccountIsNotAFullOne
    #[test]
    fn empty_account_is_not_a_full_one() {
        assert!(windows(&reading(None, None, None, None)).is_empty());
    }

    // CommandCodeParsingTests.anAnsweredAbsenceIsNotAFailedLookup
    #[test]
    fn answered_absence_is_taken_at_its_word() {
        let windows = windows(&reading(
            None,
            Some(CREDITS),
            Some(r#"{"success":true,"data":null}"#),
            Some(SUMMARY),
        ));
        assert!(!windows.iter().any(|w| w.id == "monthly"));
        assert!(windows.iter().any(|w| w.id == "credits"));
    }

    // CommandCodeParsingTests.rollingResetsAreMilliseconds
    #[test]
    fn rolling_resets_are_milliseconds() {
        let windows = all_windows();
        let five_hour = windows.iter().find(|w| w.id == "five-hour").unwrap();
        assert_eq!(
            five_hour.resets_at,
            DateTime::from_timestamp(1_788_780_000, 0)
        );
        assert!((five_hour.used_fraction - 0.25).abs() < 0.000_001);
    }

    // CommandCodeParsingTests.aWindowOverItsCapIsSpent
    #[test]
    fn window_over_its_cap_is_spent() {
        let windows = all_windows();
        let weekly = windows.iter().find(|w| w.id == "weekly").unwrap();
        assert_eq!(weekly.used_fraction, 1.);
        assert!(weekly.is_exhausted);
    }

    // CommandCodeParsingTests.unlimitedAccountsShowNoWindows
    #[test]
    fn unlimited_accounts_show_no_windows() {
        let windows = windows(&reading(None, Some(UNLIMITED), None, None));
        assert!(!windows.iter().any(|w| w.id == "five-hour"));
        let ids: Vec<&str> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["monthly"]);
    }

    // CommandCodeParsingTests.orgLimitsAreNotInverted
    #[test]
    fn org_limits_are_not_inverted() {
        let windows = all_windows();
        let daily = windows
            .iter()
            .find(|w| w.id == "org.model.anthropic/claude-opus-5.daily")
            .unwrap();
        assert!((daily.used_fraction - 0.9).abs() < 0.000_001);
        assert_eq!(daily.scope.as_deref(), Some("Claude Opus 5"));
    }

    // CommandCodeParsingTests.exceededOutranksThePercentage
    #[test]
    fn exceeded_outranks_the_percentage() {
        let windows = all_windows();
        let weekly = windows
            .iter()
            .find(|w| w.id == "org.model.moonshotai/Kimi-K3.weekly")
            .unwrap();
        assert!((weekly.used_fraction - 0.5).abs() < 0.000_001);
        assert!(weekly.is_exhausted);
    }

    // CommandCodeParsingTests.orgWideLimitsCarryNoModelName
    #[test]
    fn org_wide_limits_carry_no_model_name() {
        let windows = all_windows();
        let monthly = windows.iter().find(|w| w.id == "org.org.monthly").unwrap();
        assert_eq!(monthly.scope, None);
        assert!(monthly.resets_at.is_some());
    }

    // CommandCodeParsingTests.onlyExactIntervalsClaimALength
    #[test]
    fn only_exact_intervals_claim_a_length() {
        let windows = all_windows();
        let daily = windows
            .iter()
            .find(|w| w.id == "org.model.anthropic/claude-opus-5.daily")
            .unwrap();
        let weekly = windows
            .iter()
            .find(|w| w.id == "org.model.moonshotai/Kimi-K3.weekly")
            .unwrap();
        assert!(daily.reports_length);
        assert!(weekly.reports_length);
        let monthly = windows.iter().find(|w| w.id == "org.org.monthly").unwrap();
        assert!(!monthly.reports_length);
    }

    // CommandCodeParsingTests.limitsWithoutACeilingAreDropped
    #[test]
    fn limits_without_a_ceiling_are_dropped() {
        let windows = all_windows();
        assert_eq!(windows.len(), 6);
        assert!(!windows.iter().any(|w| w.id.ends_with(".total")));
    }

    // CommandCodeParsingTests.aCeilingWithNoRoomInItIsNotALimit
    #[test]
    fn a_ceiling_with_no_room_is_not_a_limit() {
        for ceiling in ["-1", "0"] {
            let text =
                format!(r#"{{"orgLimits":[{{"scope":"org","spent":4,"limit":{ceiling}}}]}}"#);
            let whoami: Whoami = decode(&text);
            let reading = Reading {
                whoami: Some(whoami),
                credits: None,
                subscription: None,
                summary: None,
            };
            assert!(windows(&reading).is_empty(), "ceiling {ceiling}");
        }
    }

    // CommandCodeParsingTests.orgIdsSurviveAReorder
    #[test]
    fn org_ids_survive_a_reorder() {
        let mut json: Value = serde_json::from_str(WHOAMI).unwrap();
        let mut limits = match json.get_mut("orgLimits") {
            Some(Value::Array(items)) => items.clone(),
            _ => unreachable!(),
        };
        limits.reverse();
        json["orgLimits"] = Value::Array(limits);
        let whoami: Whoami = decode(&serde_json::to_string(&json).unwrap());
        let forwards: Vec<String> = all_windows()
            .into_iter()
            .filter(|w| w.id.starts_with("org."))
            .map(|w| w.id)
            .collect();
        let backwards: Vec<String> = windows(&Reading {
            whoami: Some(whoami),
            credits: None,
            subscription: None,
            summary: None,
        })
        .into_iter()
        .filter(|w| w.id.starts_with("org."))
        .map(|w| w.id)
        .collect();
        let forward_set: std::collections::HashSet<&String> = forwards.iter().collect();
        let backward_set: std::collections::HashSet<&String> = backwards.iter().collect();
        assert_eq!(forward_set, backward_set);
        assert_eq!(forwards.len(), 3);
    }

    // CommandCodeParsingTests.planNamesArePassedThroughTidied
    #[test]
    fn plan_names_are_tidied() {
        assert_eq!(
            plan_name(Some("individual-pro")).as_deref(),
            Some("Individual Pro")
        );
        assert_eq!(
            plan_name(Some("individual_go")).as_deref(),
            Some("Individual Go")
        );
        assert_eq!(plan_name(Some("teams-pro")).as_deref(), Some("Teams Pro"));
        assert_eq!(
            plan_name(Some("individual-supernova")).as_deref(),
            Some("Individual Supernova")
        );
        assert_eq!(plan_name(Some("")), None);
        assert_eq!(plan_name(None), None);
    }

    // CommandCodeParsingTests.balanceAddsEveryPot
    #[test]
    fn balance_adds_every_pot() {
        let credits: CreditsReply = decode(CREDITS);
        let amount = remaining(Some(&credits)).unwrap();
        assert_eq!(amount.amount, 17.);
        assert_eq!(amount.currency, "USD");
        assert!(remaining(None).is_none());
    }

    // CommandCodeParsingTests.stampsInBothForms
    #[test]
    fn stamps_in_both_forms() {
        let iso: Stamp = decode(r#""2026-10-01T00:00:00Z""#);
        assert_eq!(iso.date, DateTime::from_timestamp(1_790_812_800, 0));
        assert_eq!(iso.query, "2026-10-01T00:00:00Z");
        let milliseconds: Stamp = decode("1790812800000");
        assert_eq!(
            milliseconds.date,
            DateTime::from_timestamp(1_790_812_800, 0)
        );
        assert_eq!(milliseconds.query, "1790812800000");
        let seconds: Stamp = decode("1790812800");
        assert_eq!(seconds.date, DateTime::from_timestamp(1_790_812_800, 0));
    }

    // CommandCodePlans.monthlyCredits
    #[test]
    fn plan_grants_match_the_table() {
        for (plan, grant) in [
            ("individual-go", 10.),
            ("individual-provider", 15.),
            ("individual-pro", 30.),
            ("individual-pro-v1", 80.),
            ("teams-pro", 40.),
            ("individual-goat", 70.),
            ("individual-max", 150.),
            ("individual-ultra", 300.),
        ] {
            assert_eq!(monthly_credits(Some(plan)), Some(grant));
        }
        assert_eq!(monthly_credits(Some("INDIVIDUAL_GO")), Some(10.));
        assert_eq!(monthly_credits(Some("individual-pro-v2")), None);
        assert_eq!(monthly_credits(None), None);
    }

    // Supplementary: duplicate org limits fall back to arrival order in their ids.
    #[test]
    fn duplicate_org_limits_get_distinct_ids() {
        let whoami: Whoami = decode(
            r#"{"orgLimits":[{"scope":"org","spent":1,"limit":10,"resetInterval":"daily"},{"scope":"org","spent":2,"limit":10,"resetInterval":"daily"}]}"#,
        );
        let windows = windows(&Reading {
            whoami: Some(whoami),
            credits: None,
            subscription: None,
            summary: None,
        });
        let ids: Vec<&str> = windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["org.org.daily", "org.org.daily.1"]);
    }

    // Supplementary: a plan with no status, or a non-active status, decides plan membership.
    #[test]
    fn plan_membership_from_status() {
        let active: SubscriptionReply =
            decode(r#"{"data":{"planId":"individual-pro","status":"ACTIVE"}}"#);
        let cancelled: SubscriptionReply =
            decode(r#"{"data":{"planId":"individual-pro","status":"canceled"}}"#);
        let unknown: SubscriptionReply = decode(r#"{"data":{"planId":"individual-pro"}}"#);
        let none: SubscriptionReply = decode(r#"{"data":null}"#);
        for (subscription, on_plan) in [
            (Some(active), true),
            (Some(cancelled), false),
            (Some(unknown), true),
            (Some(none), false),
            (None, true),
        ] {
            let reading = Reading {
                whoami: None,
                credits: Some(decode(CREDITS)),
                subscription,
                summary: Some(decode(SUMMARY)),
            };
            assert_eq!(is_on_a_plan(&reading), on_plan);
        }
    }

    // Supplementary: a subscription without a plan id falls back to the credits reply.
    #[test]
    fn missing_subscription_plan_id_falls_back_to_credits() {
        let reading = reading(
            None,
            Some(CREDITS),
            Some(r#"{"data":{"status":"active"}}"#),
            Some(SUMMARY),
        );
        assert_eq!(plan_id(&reading), Some("individual-pro"));
    }

    // Supplementary: an empty subscription plan id is kept and blocks the credits fallback.
    #[test]
    fn empty_subscription_plan_id_blocks_fallback() {
        let reading = reading(
            None,
            Some(CREDITS),
            Some(r#"{"data":{"planId":"","status":"active"}}"#),
            Some(SUMMARY),
        );
        assert_eq!(raw_plan_id(&reading), Some(""));
        assert_eq!(plan_id(&reading), None);
        assert_eq!(plan_name(raw_plan_id(&reading)), None);
    }
}

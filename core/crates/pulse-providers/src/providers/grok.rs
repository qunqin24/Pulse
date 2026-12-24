use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;

pub struct Grok;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Grok,
    display_name: "Grok",
    billing: Billing::Subscription,
    icon_resource: "grok",
    credential: Credential::LocalLogin,
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "grok",
    discovery_paths: &[".grok"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const BILLING_ENDPOINT: &str = "https://cli-chat-proxy.grok.com/v1/billing?format=credits";
const SETTINGS_ENDPOINT: &str = "https://cli-chat-proxy.grok.com/v1/settings";

#[derive(Deserialize)]
struct BillingReply {
    #[serde(default)]
    config: Option<Config>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    #[serde(default)]
    current_period: Option<Period>,
    #[serde(default)]
    credit_usage_percent: Option<f64>,
    #[serde(default)]
    billing_period_start: Option<String>,
    #[serde(default)]
    billing_period_end: Option<String>,
}

#[derive(Deserialize)]
struct Period {
    #[serde(default)]
    start: Option<String>,
    #[serde(default)]
    end: Option<String>,
}

#[derive(Deserialize)]
struct Settings {
    #[serde(default, rename = "subscription_tier_display")]
    subscription_tier_display: Option<String>,
}

fn parse_date(text: &str) -> Option<Instant> {
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn plan_name(settings: &Settings) -> Option<String> {
    let tier = settings
        .subscription_tier_display
        .as_deref()?
        .trim_matches(char::is_whitespace);
    if tier.is_empty() {
        None
    } else {
        Some(tier.to_owned())
    }
}

fn kind(seconds: i64) -> Kind {
    if (6 * 86_400..=8 * 86_400).contains(&seconds) {
        Kind::Weekly
    } else if (27 * 86_400..=32 * 86_400).contains(&seconds) {
        Kind::Monthly
    } else {
        Kind::Other { seconds }
    }
}

fn window(config: &Config, now: Instant) -> Option<UsageWindow> {
    let start_text = config
        .current_period
        .as_ref()
        .and_then(|period| period.start.as_deref())
        .or(config.billing_period_start.as_deref());
    let end_text = config
        .current_period
        .as_ref()
        .and_then(|period| period.end.as_deref())
        .or(config.billing_period_end.as_deref());
    let start = start_text.and_then(parse_date)?;
    let end = end_text.and_then(parse_date)?;
    if end <= start {
        return None;
    }
    let seconds = ((end.timestamp() - start.timestamp()) as f64
        + f64::from(end.timestamp_subsec_nanos()) / 1_000_000_000.0
        - f64::from(start.timestamp_subsec_nanos()) / 1_000_000_000.0)
        .round() as i64;
    let percent = config.credit_usage_percent.or_else(|| {
        if start <= now && now <= end {
            Some(0.0)
        } else {
            None
        }
    })?;
    let mut window = UsageWindow::new(
        "grok-pool",
        kind(seconds),
        (percent / 100.0).clamp(0.0, 1.0),
        seconds,
        Some(end),
    );
    window.is_exhausted = percent >= 100.0;
    Some(window)
}

enum Login {
    None,
    Expired,
    Usable(String),
}

fn stored_login(data: Option<&[u8]>, now: Instant) -> Login {
    let Some(data) = data else {
        return Login::None;
    };
    let root = match serde_json::from_slice::<Value>(data) {
        Ok(Value::Object(map)) => map,
        _ => return Login::None,
    };
    let mut saw_entry = false;
    let mut best: Option<(String, Option<Instant>)> = None;
    for entry in root.values() {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let Some(token) = entry
            .get("key")
            .and_then(Value::as_str)
            .filter(|token| !token.is_empty())
        else {
            continue;
        };
        saw_entry = true;
        let expiry = entry
            .get("expires_at")
            .and_then(Value::as_str)
            .and_then(parse_date);
        let Some(expiry) = expiry else {
            if best.is_none() {
                best = Some((token.to_owned(), None));
            }
            continue;
        };
        if expiry <= now {
            continue;
        }
        let replace = match &best {
            None => true,
            Some((_, None)) => true,
            Some((_, Some(current))) => expiry > *current,
        };
        if replace {
            best = Some((token.to_owned(), Some(expiry)));
        }
    }
    match best {
        Some((token, _)) => Login::Usable(token),
        None if saw_entry => Login::Expired,
        None => Login::None,
    }
}

fn request(url: &str, token: &str) -> Request {
    let mut request = Request::get(url);
    request
        .headers
        .insert("Authorization".into(), format!("Bearer {token}"));
    request
        .headers
        .insert("x-xai-token-auth".into(), "xai-grok-cli".into());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request
}

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

async fn fetch(token: String, account: AccountKey, ctx: &FetchContext<'_>) -> ProviderUsage {
    let reply = match ctx.env.http.send(request(BILLING_ENDPOINT, &token)).await {
        Ok(reply) => reply,
        Err(_) => return unavailable(account, Unavailability::Unreachable),
    };
    match reply.status {
        200 => {}
        401 | 403 => {
            let reason = if account.is_primary() {
                Unavailability::GrokLoginExpired
            } else {
                Unavailability::SignedOut
            };
            return unavailable(account, reason);
        }
        429 => return unavailable(account, Unavailability::RateLimited),
        _ => return unavailable(account, Unavailability::ServerError),
    }
    let Ok(billing) = serde_json::from_slice::<BillingReply>(&reply.body) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(config) = billing.config.as_ref() else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let now = ctx.env.clock.now();
    let Some(found) = window(config, now) else {
        return unavailable(account, Unavailability::NoLimitsReported);
    };

    let plan = async {
        let mut settings_request = request(SETTINGS_ENDPOINT, &token);
        settings_request.timeout = Duration::from_secs(4);
        let reply = ctx.env.http.send(settings_request).await.ok()?;
        if reply.status != 200 {
            return None;
        }
        let settings = serde_json::from_slice::<Settings>(&reply.body).ok()?;
        plan_name(&settings)
    }
    .await;

    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = vec![found];
    usage.plan = plan;
    usage
}

#[async_trait]
impl UsageProvider for Grok {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let account = ctx.account.clone();
        let token = if account.is_primary() {
            let paths = ctx.env.paths.as_ref();
            let folder = paths
                .config("grok")
                .map_or_else(|| paths.home().join(".grok"), std::path::Path::to_owned);
            let data = ctx.env.files.read(&folder.join("auth.json"));
            match stored_login(data.as_deref(), ctx.env.clock.now()) {
                Login::None => {
                    return unavailable(account, Unavailability::GrokSignInRequired);
                }
                Login::Expired => {
                    return unavailable(account, Unavailability::GrokLoginExpired);
                }
                Login::Usable(token) => token,
            }
        } else {
            ctx.credential.clone().unwrap_or_default()
        };
        fetch(token, account, &ctx).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTH_MULTIPLE: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/grok-auth-multiple.json");
    const AUTH_EXPIRED: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/grok-auth-expired.json");
    const AUTH_UNDATED: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/grok-auth-undated-only.json");
    const AUTH_NO_KEY: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/grok-auth-no-key.json");
    const BILLING_WEEKLY: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/grok-billing-weekly.json");
    const BILLING_MONTHLY: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/grok-billing-monthly.json");
    const BILLING_OTHER: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/grok-billing-other-length.json");
    const BILLING_ACTIVE: &str = include_str!(
        "../../../../../Tests/PulseTests/Fixtures/grok-billing-percent-absent-active.json"
    );
    const BILLING_ENDED: &str = include_str!(
        "../../../../../Tests/PulseTests/Fixtures/grok-billing-percent-absent-ended.json"
    );
    const BILLING_NO_TIMES: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/grok-billing-no-timestamps.json");
    const BILLING_EXHAUSTED: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/grok-billing-exhausted.json");
    const SETTINGS: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/grok-settings.json");
    const SETTINGS_BLANK: &str =
        include_str!("../../../../../Tests/PulseTests/Fixtures/grok-settings-blank.json");

    fn now() -> Instant {
        DateTime::parse_from_rfc3339("2026-05-20T08:00:00.000Z")
            .expect("timestamp")
            .to_utc()
    }

    fn config(text: &str) -> Config {
        serde_json::from_str::<BillingReply>(text)
            .expect("billing")
            .config
            .expect("config")
    }

    // GrokParsingTests.allExpiredEntriesReadAsExpired
    #[test]
    fn all_expired_entries_read_as_expired() {
        assert!(matches!(
            stored_login(Some(AUTH_EXPIRED.as_bytes()), now()),
            Login::Expired
        ));
    }

    // GrokParsingTests.freshestUnexpiredEntryWins
    #[test]
    fn freshest_unexpired_entry_wins() {
        match stored_login(Some(AUTH_MULTIPLE.as_bytes()), now()) {
            Login::Usable(token) => assert_eq!(token, "fresh-token"),
            _ => panic!("expected usable login"),
        }
    }

    // GrokParsingTests.undatedEntryIsUsableAlone
    #[test]
    fn undated_entry_is_usable_alone() {
        match stored_login(Some(AUTH_UNDATED.as_bytes()), now()) {
            Login::Usable(token) => assert_eq!(token, "undated-token"),
            _ => panic!("expected usable login"),
        }
    }

    // GrokParsingTests.entryWithoutAKeyIsNotASignIn
    #[test]
    fn entry_without_a_key_is_not_a_sign_in() {
        assert!(matches!(
            stored_login(Some(AUTH_NO_KEY.as_bytes()), now()),
            Login::None
        ));
    }

    // GrokParsingTests.normalReplyBecomesOneWeeklyWindow
    #[test]
    fn normal_reply_becomes_one_weekly_window() {
        let window = window(&config(BILLING_WEEKLY), now()).expect("window");
        assert_eq!(window.id, "grok-pool");
        assert_eq!(window.kind, Kind::Weekly);
        assert_eq!(window.scope, None);
        assert!((window.used_fraction - 0.425).abs() < 0.000_001);
        assert_eq!(window.window_seconds, 7 * 86_400);
        assert_eq!(window.resets_at, DateTime::from_timestamp(1_767_830_400, 0));
        assert!(window.reports_length);
        assert!(!window.is_exhausted);
    }

    // GrokParsingTests.aroundThirtyDaysIsMonthly
    #[test]
    fn around_thirty_days_is_monthly() {
        let window = window(&config(BILLING_MONTHLY), now()).expect("window");
        assert_eq!(window.kind, Kind::Monthly);
    }

    // GrokParsingTests.unfamiliarLengthIsOther
    #[test]
    fn unfamiliar_length_is_other() {
        let window = window(&config(BILLING_OTHER), now()).expect("window");
        assert_eq!(
            window.kind,
            Kind::Other {
                seconds: 2 * 86_400
            }
        );
    }

    // GrokParsingTests.absentPercentageInsideARunningPeriodIsZero
    #[test]
    fn absent_percentage_inside_a_running_period_is_zero() {
        let window = window(&config(BILLING_ACTIVE), now()).expect("window");
        assert_eq!(window.used_fraction, 0.0);
    }

    // GrokParsingTests.absentPercentageInAnEndedPeriodProducesNoWindow
    #[test]
    fn absent_percentage_in_an_ended_period_produces_no_window() {
        assert!(window(&config(BILLING_ENDED), now()).is_none());
    }

    // GrokParsingTests.noTimestampsProducesNoWindow
    #[test]
    fn no_timestamps_produces_no_window() {
        assert!(window(&config(BILLING_NO_TIMES), now()).is_none());
    }

    // GrokParsingTests.percentageOver100IsExhausted
    #[test]
    fn percentage_over_100_is_exhausted() {
        let window = window(&config(BILLING_EXHAUSTED), now()).expect("window");
        assert_eq!(window.used_fraction, 1.0);
        assert!(window.is_exhausted);
    }

    // GrokParsingTests.exhaustedThreshold
    #[test]
    fn exhausted_threshold() {
        for (percent, spent) in [(99.9, false), (100.0, true)] {
            let json = format!(
                r#"{{"config":{{"currentPeriod":{{"start":"2026-01-01T00:00:00Z","end":"2026-01-08T00:00:00Z"}},"creditUsagePercent":{percent}}}}}"#
            );
            let window = window(&config(&json), now()).expect("window");
            assert_eq!(window.is_exhausted, spent);
        }
    }

    // GrokParsingTests.planNameIsReadAndTrimmed
    #[test]
    fn plan_name_is_read_and_trimmed() {
        let settings: Settings = serde_json::from_str(SETTINGS).expect("settings");
        assert_eq!(plan_name(&settings).as_deref(), Some("SuperGrok"));
    }

    // GrokParsingTests.blankPlanNameIsNil
    #[test]
    fn blank_plan_name_is_nil() {
        let settings: Settings = serde_json::from_str(SETTINGS_BLANK).expect("settings");
        assert_eq!(plan_name(&settings), None);
    }

    // GrokParsingTests.missingPlanFieldIsNil
    #[test]
    fn missing_plan_field_is_nil() {
        let settings: Settings = serde_json::from_str("{}").expect("settings");
        assert_eq!(plan_name(&settings), None);
    }

    // GrokParsingTests.replyWithNoConfigDecodesButReportsNothing
    #[test]
    fn reply_with_no_config_decodes_but_reports_nothing() {
        let billing: BillingReply = serde_json::from_str("{}").expect("billing");
        assert!(billing.config.is_none());
    }
}

use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::DateTime;
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use serde::Deserialize;

pub struct V2ex;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::V2ex,
    display_name: "V2EX",
    billing: Billing::Subscription,
    icon_resource: "v2ex",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "v2ex",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://edge.v2ex.com/api/v2/chat/quota";
const WINDOW_SECONDS: i64 = 5 * 3_600;

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

fn instant_from_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let whole = seconds.floor();
    let fraction = seconds - whole;
    let mut secs = whole as i64;
    let mut nanos = (fraction * 1_000_000_000.0).round() as i64;
    if nanos >= 1_000_000_000 {
        secs = secs.checked_add(1)?;
        nanos -= 1_000_000_000;
    }
    if !(0..1_000_000_000).contains(&nanos) {
        return None;
    }
    DateTime::from_timestamp(secs, nanos as u32)
}

fn fraction(used: Option<f64>, total: Option<f64>) -> Option<f64> {
    let total = total?;
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let used = used?;
    if !used.is_finite() {
        return None;
    }
    Some((used / total).clamp(0.0, 1.0))
}

fn is_spent(remaining: Option<f64>) -> bool {
    remaining.is_some_and(|value| value.is_finite() && value <= 0.0)
}

fn date(seconds: Option<f64>) -> Option<Instant> {
    let seconds = seconds?;
    if !seconds.is_finite() || seconds <= 0.0 {
        return None;
    }
    instant_from_seconds(seconds)
}

#[derive(Deserialize)]
struct Quota {
    active: Option<bool>,
    total_tokens: Option<f64>,
    used_tokens: Option<f64>,
    remaining_tokens: Option<f64>,
    #[serde(rename = "period_start")]
    _period_start: Option<f64>,
    period_end: Option<f64>,
    extra_usage: Option<Extra>,
}

#[derive(Deserialize)]
struct Extra {
    pack_count: Option<i64>,
    total_tokens: Option<f64>,
    used_tokens: Option<f64>,
    remaining_tokens: Option<f64>,
}

#[derive(Deserialize)]
struct Reply {
    success: Option<bool>,
    result: Option<Quota>,
}

fn windows(quota: &Quota) -> Vec<UsageWindow> {
    let mut windows = vec![];
    let active = quota.active.unwrap_or(false);
    if let Some(used) = fraction(quota.used_tokens, quota.total_tokens) {
        let mut window = UsageWindow::new(
            "window",
            Kind::FiveHour,
            used,
            WINDOW_SECONDS,
            if active { date(quota.period_end) } else { None },
        );
        window.reports_length = active;
        window.is_exhausted = is_spent(quota.remaining_tokens);
        windows.push(window);
    }
    if let Some(extra) = quota.extra_usage.as_ref() {
        if extra.pack_count.unwrap_or(0) > 0 {
            if let Some(used) = fraction(extra.used_tokens, extra.total_tokens) {
                let mut window = UsageWindow::new("extra", Kind::TopUp, used, 30 * 86_400, None);
                window.reports_length = false;
                window.is_exhausted = is_spent(extra.remaining_tokens);
                windows.push(window);
            }
        }
    }
    windows
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(body) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    if reply.success == Some(false) {
        return unavailable(account, Unavailability::ApiKeyRefused);
    }
    let Some(quota) = reply.result.as_ref() else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let windows = windows(quota);
    if windows.is_empty() {
        return unavailable(account, Unavailability::NoLimitsReported);
    }
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage
}

#[async_trait]
impl UsageProvider for V2ex {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.credential.as_deref().filter(|key| !key.is_empty()) else {
            return unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let request = profile_http::bearer(ENDPOINT, key);
        let reply = match ctx.env.http.send(request).await {
            Ok(reply) => reply,
            Err(_) => return unavailable(ctx.account, Unavailability::Unreachable),
        };
        match reply.status {
            200 => reading(&reply.body, ctx.account, ctx.env.clock.now()),
            401 | 403 => unavailable(ctx.account, Unavailability::ApiKeyRefused),
            429 => unavailable(ctx.account, Unavailability::RateLimited),
            _ => unavailable(ctx.account, Unavailability::ServerError),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixed_now() -> Instant {
        DateTime::from_timestamp(1_779_264_000, 0).unwrap_or_default()
    }

    fn quota(value: serde_json::Value) -> Quota {
        serde_json::from_value(value).unwrap_or(Quota {
            active: None,
            total_tokens: None,
            used_tokens: None,
            remaining_tokens: None,
            _period_start: None,
            period_end: None,
            extra_usage: None,
        })
    }

    fn active_quota() -> Quota {
        quota(json!({
            "active": true,
            "total_tokens": 8020000, "used_tokens": 2005000, "remaining_tokens": 6015000,
            "used_percent": 25, "period_start": 1758528000, "period_end": 1758546000,
            "extra_usage": {
                "pack_count": 1, "total_tokens": 12000000,
                "used_tokens": 34897, "remaining_tokens": 11965103
            }
        }))
    }

    fn inactive_quota() -> Quota {
        quota(json!({
            "active": false,
            "total_tokens": 8020000, "used_tokens": 0, "remaining_tokens": 8020000,
            "used_percent": 0, "period_start": 0, "period_end": 0,
            "extra_usage": {
                "pack_count": 0, "total_tokens": 0,
                "used_tokens": 0, "remaining_tokens": 0
            }
        }))
    }

    // V2EXParsingTests.activeWindowHasAClock
    #[test]
    fn active_window_has_a_clock() {
        let windows = windows(&active_quota());
        let window = windows.first().expect("window");
        assert_eq!(window.kind, Kind::FiveHour);
        assert!((window.used_fraction - 0.25).abs() < 0.0001);
        assert_eq!(window.window_seconds, 5 * 3_600);
        assert!(window.reports_length);
        assert_eq!(window.resets_at, date(Some(1_758_546_000.0)));
    }

    // V2EXParsingTests.inactiveWindowHasNoClock
    #[test]
    fn inactive_window_has_no_clock() {
        let windows = windows(&inactive_quota());
        let window = windows.first().expect("window");
        assert_eq!(window.used_fraction, 0.0);
        assert_eq!(window.resets_at, None);
        assert!(!window.reports_length);
        assert_eq!(window.elapsed_fraction(fixed_now()), None);
    }

    // V2EXParsingTests.extraPackIsItsOwnWindow
    #[test]
    fn extra_pack_is_its_own_window() {
        let windows = windows(&active_quota());
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["window", "extra"]
        );
        let pack = &windows[1];
        assert_eq!(pack.kind, Kind::TopUp);
        assert!((pack.used_fraction - 34_897.0 / 12_000_000.0).abs() < 0.000001);
        assert_eq!(pack.resets_at, None);
        assert!(!pack.reports_length);
    }

    // V2EXParsingTests.noPackMeansNoWindow
    #[test]
    fn no_pack_means_no_window() {
        let windows = windows(&inactive_quota());
        assert_eq!(windows.len(), 1);
    }

    // V2EXParsingTests.topUpNeverReadsAsAReset
    #[test]
    fn top_up_never_reads_as_a_reset() {
        let windows = windows(&active_quota());
        let pack = windows.last().expect("pack");
        assert!(!pack.has_turned_over(0.9, None));
    }

    // V2EXParsingTests.zeroIsNotADate
    #[test]
    fn zero_is_not_a_date() {
        assert_eq!(date(Some(0.0)), None);
        assert_eq!(date(None), None);
        assert_eq!(date(Some(-1.0)), None);
        assert!(date(Some(1_758_546_000.0)).is_some());
    }

    // V2EXParsingTests.spentComesFromTheProvider
    #[test]
    fn spent_comes_from_the_provider() {
        assert!(!is_spent(None));
        assert!(!is_spent(Some(1.0)));
        assert!(is_spent(Some(0.0)));
    }

    // V2EXParsingTests.zeroTotalProducesNoFraction
    #[test]
    fn zero_total_produces_no_fraction() {
        assert_eq!(fraction(Some(5.0), Some(0.0)), None);
        assert_eq!(fraction(Some(5.0), None), None);
        assert_eq!(fraction(None, Some(100.0)), None);
    }
}

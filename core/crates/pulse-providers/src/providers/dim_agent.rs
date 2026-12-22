use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Amounts, Expiry, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use pulse_platform::{Command, ProcessError};
use serde::Deserialize;
use std::{collections::HashMap, path::Path, time::Duration};

pub struct DimAgent;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::DimAgent,
    display_name: "DimAgent",
    billing: Billing::Subscription,
    icon_resource: "dimagent",
    credential: Credential::LocalLogin,
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "dimagent",
    discovery_paths: &[".dimcode"],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: true,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[derive(Deserialize)]
struct Reply {
    subscription: Option<Subscription>,
    credits: Option<Credits>,
    feature_meters: Option<Vec<Meter>>,
}

#[derive(Deserialize)]
struct Subscription {
    product: Option<Product>,
}

#[derive(Deserialize)]
struct Product {
    name: Option<String>,
}

#[derive(Deserialize)]
struct Credits {
    subscription_bucket: Option<Bucket>,
    addon_buckets: Option<Vec<Bucket>>,
}

#[derive(Deserialize)]
struct Bucket {
    id: Option<i64>,
    total_units: Option<f64>,
    used_units: Option<f64>,
    remaining_units: Option<f64>,
    expires_at: Option<String>,
    status: Option<String>,
    window_states: Option<Vec<TokenWindow>>,
}

#[derive(Deserialize)]
struct TokenWindow {
    id: Option<i64>,
    window_duration_hours: Option<f64>,
    window_token_cap: Option<f64>,
    window_token_used: Option<f64>,
    window_expires_at: Option<String>,
}

#[derive(Deserialize)]
struct Meter {
    feature_key: Option<String>,
    total_allowance: Option<f64>,
    total_used: Option<f64>,
    total_remaining: Option<f64>,
    unlimited: Option<bool>,
    period_end: Option<String>,
}

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|text| !text.is_empty())?;
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn exit_reason(stderr: &str) -> Unavailability {
    let text = stderr.to_lowercase();
    if ["not logged in", "not signed in"]
        .iter()
        .any(|phrase| text.contains(phrase))
    {
        return Unavailability::LocalLoginMissing;
    }
    if ["dim auth login", "unauthorized", "token expired"]
        .iter()
        .any(|phrase| text.contains(phrase))
    {
        return Unavailability::LocalLoginExpired;
    }
    if text.contains("429") || text.contains("rate limit") {
        return Unavailability::RateLimited;
    }
    Unavailability::Unreachable
}

fn amounts(used: Option<f64>, remaining: Option<f64>, total: Option<f64>) -> Option<Amounts> {
    let used = used?;
    let total = total?;
    if !used.is_finite() || used < 0.0 || !total.is_finite() || total <= 0.0 {
        return None;
    }
    let fraction = used / total;
    if !fraction.is_finite() {
        return None;
    }
    if let Some(remaining) = remaining {
        if !remaining.is_finite() || remaining < 0.0 {
            return None;
        }
    }
    Some(Amounts {
        used,
        remaining,
        limit: total,
        currency: None,
    })
}

fn expiry_at(amount: f64, at: Instant) -> Expiry {
    Expiry {
        amount,
        at,
        covers_remainder: Some(true),
        lots: None,
        total_amount: None,
    }
}

fn window(bucket: &Bucket, id: String, kind: Kind, now: Instant) -> Option<UsageWindow> {
    let status = bucket.status.as_deref()?;
    if status != "active" && status != "exhausted" {
        return None;
    }
    let amounts = amounts(
        bucket.used_units,
        bucket.remaining_units,
        bucket.total_units,
    )?;
    let expiry = parse_date(bucket.expires_at.as_deref());
    if let Some(expiry) = expiry {
        if expiry <= now || amounts.remaining.is_none() {
            return None;
        }
    }
    let cycle_id = bucket.id.map(|id| format!("bucket:{id}"));
    let next_expiry = expiry.and_then(|at| amounts.remaining.map(|amount| expiry_at(amount, at)));
    let used_fraction = amounts.used / amounts.limit;
    let mut entry = UsageWindow::new(id, kind, used_fraction, 0, None);
    entry.reports_length = false;
    entry.is_exhausted = status == "exhausted";
    entry.next_expiry = next_expiry;
    entry.amounts = Some(amounts);
    entry.cycle_id = cycle_id;
    Some(entry)
}

fn token_windows(bucket: &Bucket, parent: &str, now: Instant) -> Vec<UsageWindow> {
    let mut occurrences: HashMap<String, usize> = HashMap::new();
    let bucket_expiry = parse_date(bucket.expires_at.as_deref());
    let cycle_id = bucket.id.map(|id| format!("bucket:{id}"));
    let mut windows = vec![];
    let Some(states) = bucket.window_states.as_ref() else {
        return windows;
    };
    for token in states {
        let Some(hours) = token.window_duration_hours else {
            continue;
        };
        if !hours.is_finite() || hours <= 0.0 || hours > UsageWindow::LONGEST_LENGTH as f64 / 3600.0
        {
            continue;
        }
        let seconds_float = hours * 3600.0;
        if !seconds_float.is_finite()
            || seconds_float.fract() != 0.0
            || seconds_float < 1.0
            || seconds_float > i64::MAX as f64
        {
            continue;
        }
        let seconds = seconds_float as i64;
        let Some(length) = UsageWindow::length(seconds, 1) else {
            continue;
        };
        let Some(amounts) = amounts(token.window_token_used, None, token.window_token_cap) else {
            continue;
        };
        let key = match token.id {
            Some(id) => format!("id:{id}"),
            None => format!("seconds:{length}"),
        };
        let occurrence = occurrences.get(&key).copied().unwrap_or(0);
        occurrences.insert(key.clone(), occurrence + 1);
        let reset = parse_date(token.window_expires_at.as_deref());
        if token.window_expires_at.is_some() && reset.is_none() {
            continue;
        }
        if let Some(reset) = reset {
            if reset <= now {
                continue;
            }
        }
        let kind = match length {
            18_000 => Kind::FiveHour,
            86_400 => Kind::Daily,
            604_800 => Kind::Weekly,
            other => Kind::Other { seconds: other },
        };
        let mut entry = UsageWindow::new(
            format!("{parent}.tokens.{key}.{occurrence}"),
            kind,
            amounts.used / amounts.limit,
            length,
            reset,
        );
        entry.next_expiry =
            bucket_expiry.map(|at| expiry_at((amounts.limit - amounts.used).max(0.0), at));
        entry.amounts = Some(amounts);
        entry.cycle_id = cycle_id.clone();
        windows.push(entry);
    }
    windows
}

fn reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    use Unavailability::*;
    let Ok(reply) = serde_json::from_slice::<Reply>(data) else {
        return ProviderUsage::unavailable(account, UnreadableReply);
    };
    let mut windows: Vec<UsageWindow> = vec![];
    if let Some(bucket) = reply
        .credits
        .as_ref()
        .and_then(|credits| credits.subscription_bucket.as_ref())
    {
        if let Some(entry) = window(
            bucket,
            "dimagent.subscription".into(),
            Kind::PlanCredits,
            now,
        ) {
            let parent = entry.id.clone();
            windows.push(entry);
            windows.extend(token_windows(bucket, &parent, now));
        }
    }
    if let Some(addons) = reply
        .credits
        .as_ref()
        .and_then(|credits| credits.addon_buckets.as_ref())
    {
        for bucket in addons {
            let Some(id) = bucket.id else {
                continue;
            };
            let Some(entry) = window(bucket, format!("dimagent.addon.{id}"), Kind::TopUp, now)
            else {
                continue;
            };
            if windows.iter().any(|existing| existing.id == entry.id) {
                continue;
            }
            let parent = entry.id.clone();
            windows.push(entry);
            windows.extend(token_windows(bucket, &parent, now));
        }
    }
    if let Some(meters) = reply.feature_meters.as_ref() {
        for meter in meters {
            if meter.feature_key.as_deref() != Some("web_search") || meter.unlimited == Some(true) {
                continue;
            }
            let Some(amounts) = amounts(
                meter.total_used,
                meter.total_remaining,
                meter.total_allowance,
            ) else {
                continue;
            };
            if windows
                .iter()
                .any(|existing| existing.id == "dimagent.web_search")
            {
                continue;
            }
            let used_fraction = amounts.used / amounts.limit;
            let mut entry = UsageWindow::new(
                "dimagent.web_search",
                Kind::Credits,
                used_fraction,
                0,
                parse_date(meter.period_end.as_deref()),
            );
            entry.scope = Some("Web Search".into());
            entry.reports_length = false;
            entry.amounts = Some(amounts);
            windows.push(entry);
        }
    }
    if windows.is_empty() {
        return ProviderUsage::unavailable(account, NoLimitsReported);
    }
    let plan = reply
        .subscription
        .as_ref()
        .and_then(|subscription| subscription.product.as_ref())
        .and_then(|product| product.name.clone());
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    usage
}

fn command_name(binary: &Path) -> String {
    binary
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("dim")
        .to_owned()
}

#[async_trait]
impl UsageProvider for DimAgent {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        use Unavailability::*;
        let Some(binary) = ctx.env.processes.find("dim") else {
            return ProviderUsage::unavailable(ctx.account, LocalAppMissing);
        };
        let command = Command {
            command: command_name(&binary),
            arguments: vec!["usage".into(), "--json".into()],
            stdin: None,
        };
        let now = ctx.env.clock.now();
        match ctx
            .env
            .processes
            .run_bounded(command, Duration::from_secs(20), 256 * 1024, &|| true)
            .await
        {
            Ok(output) => {
                if output.exit_code == 0 {
                    reading(&output.stdout, ctx.account, now)
                } else {
                    ProviderUsage::unavailable(
                        ctx.account,
                        exit_reason(&String::from_utf8_lossy(&output.stderr)),
                    )
                }
            }
            Err(ProcessError::TimedOut) => ProviderUsage::unavailable(ctx.account, Unreachable),
            Err(_) => ProviderUsage::unavailable(ctx.account, LocalAppMissing),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // DimAgentTests.registration
    #[test]
    fn metadata() {
        assert_eq!(META.id, ProviderId::DimAgent);
        assert!(matches!(META.billing, Billing::Subscription));
        assert!(matches!(META.credential, Credential::LocalLogin));
        assert!(!META.spending_is_watched_locally);
        assert!(META.expires_whole_buckets);
    }

    // DimAgentTests.errors
    #[test]
    fn exit_reasons() {
        assert_eq!(
            exit_reason("Run dim auth login"),
            Unavailability::LocalLoginExpired
        );
        assert_eq!(exit_reason("HTTP 429"), Unavailability::RateLimited);
        assert_eq!(
            exit_reason("Connection refused"),
            Unavailability::Unreachable
        );
    }

    // DimAgentTests.cachedExpiry
    #[test]
    fn whole_bucket_expiry() {
        let sample = r#"{"subscription":{"product":{"name":"Max套餐"}},
         "credits":{"subscription_bucket":{"id":1,"status":"active","total_units":100000,
           "used_units":88000,"remaining_units":12000,"expires_at":"2026-11-13T02:33:55.398Z"},
           "addon_buckets":[]},
         "feature_meters":[{"feature_key":"web_search","total_allowance":5500,
           "total_used":100,"total_remaining":5400,"unlimited":false,"period_end":"2026-11-13T02:33:55.398Z"}]}"#;
        let expiry = parse_date(Some("2026-11-13T02:33:55.398Z")).unwrap();
        let now = expiry - chrono::TimeDelta::seconds(10);
        let usage = reading(
            sample.as_bytes(),
            AccountKey::primary(ProviderId::DimAgent),
            now,
        );
        assert_eq!(
            usage
                .current(expiry - chrono::TimeDelta::seconds(1))
                .map(|u| u.windows.len()),
            Some(2)
        );
        assert!(usage.current(expiry).is_none());
        let mut partial = usage.clone();
        if let Some(entry) = partial.windows.first_mut() {
            if let Some(next) = entry.next_expiry.as_mut() {
                next.covers_remainder = Some(false);
            }
        }
        assert_eq!(
            partial.current(expiry).map(|u| u
                .windows
                .iter()
                .map(|w| w.id.clone())
                .collect::<Vec<_>>()),
            Some(vec!["dimagent.subscription".to_owned()])
        );
        let mut staggered = usage;
        if let Some(entry) = staggered.windows.first_mut() {
            if let Some(next) = entry.next_expiry.as_mut() {
                next.lots = Some(2);
                next.total_amount = Some(12000.0);
            }
        }
        assert_eq!(
            staggered.current(expiry).map(|u| u
                .windows
                .iter()
                .map(|w| w.id.clone())
                .collect::<Vec<_>>()),
            Some(vec!["dimagent.subscription".to_owned()])
        );
    }
}

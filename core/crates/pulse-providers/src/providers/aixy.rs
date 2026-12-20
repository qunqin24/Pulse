use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

pub struct Aixy;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Aixy,
    display_name: "Aixy",
    billing: Billing::Api,
    icon_resource: "extension",
    brand_colour: None,
    credential: Credential::ApiKey { optional: false },
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "aixy",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://api.aixy-gateway.com/v1/usage";

#[derive(Deserialize)]
struct Reply {
    object: Option<String>,
    currency: Option<String>,
    key: Option<Key>,
    budgets: Option<Vec<Budget>>,
}
#[derive(Deserialize)]
struct Key {
    id: Option<String>,
    project_id: Option<String>,
}
#[derive(Deserialize)]
struct Budget {
    id: Option<String>,
    interval: Option<String>,
    enforcement: Option<String>,
    limit_usd: Option<Amount>,
    applies_to: Option<Vec<Target>>,
    availability: Option<Availability>,
    spend_status: Option<String>,
    spend_usd: Option<Amount>,
    resets_at: Option<String>,
}
#[derive(Deserialize)]
struct Target {
    api_key_id: Option<String>,
    project_id: Option<String>,
}
#[derive(Deserialize)]
struct Availability {
    status: Option<String>,
    spent_usd: Option<Amount>,
    reserved_usd: Option<Amount>,
}
struct Amount {
    value: Option<f64>,
}
impl<'de> Deserialize<'de> for Amount {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let number = match value {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s
                .trim_matches(|c: char| {
                    c == '\t'
                        || (c.is_whitespace()
                            && !matches!(
                                c,
                                '\n' | '\r'
                                    | '\u{0B}'
                                    | '\u{0C}'
                                    | '\u{85}'
                                    | '\u{2028}'
                                    | '\u{2029}'
                            ))
                })
                .parse::<f64>()
                .ok(),
            _ => None,
        };
        Ok(Self { value: number })
    }
}

#[derive(Clone, Copy)]
struct Period {
    kind: Kind,
    seconds: i64,
    reports_length: bool,
}
fn period(interval: &str) -> Option<(usize, Period)> {
    match interval {
        "daily" => Some((
            0,
            Period {
                kind: Kind::Daily,
                seconds: 86_400,
                reports_length: true,
            },
        )),
        "weekly" => Some((
            1,
            Period {
                kind: Kind::Weekly,
                seconds: 7 * 86_400,
                reports_length: true,
            },
        )),
        "monthly" => Some((
            2,
            Period {
                kind: Kind::Monthly,
                seconds: 30 * 86_400,
                reports_length: false,
            },
        )),
        "lifetime" => Some((
            3,
            Period {
                kind: Kind::Spend,
                seconds: 365 * 86_400,
                reports_length: false,
            },
        )),
        _ => None,
    }
}
fn date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|s| !s.is_empty())?;
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}
struct Candidate {
    window: UsageWindow,
    hard: bool,
}
fn reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(data) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let (Some(key), Some(budgets)) = (reply.key, reply.budgets) else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(key_id) = key.id else {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    };
    if reply.object.as_deref() != Some("key.usage") || reply.currency.as_deref() != Some("USD") {
        return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
    }
    let mut slots: Vec<Option<Candidate>> = (0..4).map(|_| None).collect();
    for budget in budgets {
        let Some(id) = budget.id else { continue };
        let Some(interval) = budget.interval else {
            continue;
        };
        let Some((slot, span)) = period(&interval) else {
            continue;
        };
        let Some(targets) = budget.applies_to else {
            continue;
        };
        if targets.is_empty()
            || !targets.iter().all(|target| {
                target.api_key_id.as_deref() == Some(key_id.as_str())
                    && target.project_id == key.project_id
            })
        {
            continue;
        }
        let Some(limit) = budget.limit_usd.and_then(|amount| amount.value) else {
            continue;
        };
        if !limit.is_finite() || limit <= 0.0 {
            continue;
        }
        let hard = budget.enforcement.as_deref() == Some("hard");
        if !hard && budget.enforcement.as_deref() != Some("monitor") {
            continue;
        }
        let used = if hard {
            let Some(availability) = budget.availability else {
                continue;
            };
            if availability.status.as_deref() != Some("available") {
                continue;
            }
            let (Some(spent), Some(reserved)) = (
                availability.spent_usd.and_then(|amount| amount.value),
                availability.reserved_usd.and_then(|amount| amount.value),
            ) else {
                continue;
            };
            spent + reserved
        } else {
            if budget.spend_status.as_deref() != Some("available") {
                continue;
            }
            let Some(used) = budget.spend_usd.and_then(|amount| amount.value) else {
                continue;
            };
            used
        };
        if !used.is_finite() || used < 0.0 {
            continue;
        }
        let fraction = used / limit;
        let resets_at = if interval == "lifetime" {
            None
        } else {
            date(budget.resets_at.as_deref())
        };
        let mut window = UsageWindow::new(
            format!("aixy.{id}"),
            span.kind,
            fraction,
            span.seconds,
            resets_at,
        );
        window.reports_length = span.reports_length;
        window.is_exhausted = fraction >= 1.0;
        let candidate = Candidate { window, hard };
        let replaces = match slots.get(slot).and_then(|s| s.as_ref()) {
            Some(existing) => {
                if existing.hard != candidate.hard {
                    !existing.hard
                } else {
                    existing.window.used_fraction < candidate.window.used_fraction
                }
            }
            None => true,
        };
        if replaces {
            if let Some(entry) = slots.get_mut(slot) {
                *entry = Some(candidate);
            }
        }
    }
    let mut windows: Vec<UsageWindow> = slots.into_iter().flatten().map(|c| c.window).collect();
    if windows.is_empty() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    windows.sort_by_key(|w| w.window_seconds);
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage
}

#[async_trait]
impl UsageProvider for Aixy {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let request = profile_http::bearer(ENDPOINT, key);
        match ctx.env.http.send(request).await {
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
            Ok(reply) => match profile_http::classify(reply, Unavailability::ApiKeyRefused) {
                Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
                Ok(body) => reading(&body, ctx.account, ctx.env.clock.now()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::Aixy)
    }
    fn now() -> Instant {
        DateTime::parse_from_rfc3339("2026-06-20T08:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    // AixyTests.budgets
    #[test]
    fn budgets() {
        let usage = reading(
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/aixy-usage.json"),
            account(),
            now(),
        );
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == account());
        let kinds: Vec<Kind> = usage.windows.iter().map(|w| w.kind).collect();
        assert_eq!(kinds, [Kind::Daily, Kind::Monthly, Kind::Spend]);
        assert_eq!(usage.windows[0].id, "aixy.b_key_daily");
        assert!((usage.windows[0].used_fraction - 0.3).abs() < 1e-9);
        assert!(usage.windows[0].reports_length);
        assert_eq!(
            usage.windows[0].resets_at,
            Some(
                DateTime::parse_from_rfc3339("2026-09-21T00:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc)
            )
        );
        assert!((usage.windows[1].used_fraction - 0.25).abs() < 1e-9);
        assert!(!usage.windows[1].reports_length);
        assert_eq!(
            usage.windows[1].resets_at,
            Some(
                DateTime::parse_from_rfc3339("2026-10-01T00:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc)
            )
        );
        assert!((usage.windows[2].used_fraction - 0.125).abs() < 1e-9);
        assert_eq!(usage.windows[2].resets_at, None);
    }

    // AixyTests.leftOff
    #[test]
    fn left_off() {
        let usage = reading(
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/aixy-usage.json"),
            account(),
            now(),
        );
        assert!(!usage.windows.iter().any(|w| w.id == "aixy.b_org_weekly"));
        assert!(!usage.windows.iter().any(|w| w.id == "aixy.b_other_key"));
        assert!(!usage.windows.iter().any(|w| w.kind == Kind::Weekly));
    }

    // AixyTests.nearest
    #[test]
    fn nearest() {
        let json = r#"{"object":"key.usage","currency":"USD","key":{"id":"k","project_id":"p"},"budgets":[
         {"id":"a","interval":"weekly","enforcement":"hard","limit_usd":10,"applies_to":[{"api_key_id":"k","project_id":"p"}],
          "availability":{"status":"available","spent_usd":1,"reserved_usd":0}},
         {"id":"b","interval":"weekly","enforcement":"hard","limit_usd":10,"applies_to":[{"api_key_id":"k","project_id":"p"}],
          "availability":{"status":"available","spent_usd":6,"reserved_usd":"1.5"}}]}"#;
        let usage = reading(json.as_bytes(), account(), now());
        let ids: Vec<&str> = usage.windows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["aixy.b"]);
        assert!((usage.windows[0].used_fraction - 0.75).abs() < 1e-9);
    }

    // AixyTests.noBudgets
    #[test]
    fn no_budgets() {
        let json = r#"{"object":"key.usage","currency":"USD","key":{"id":"k"},"budgets":[]}"#;
        let usage = reading(json.as_bytes(), account(), now());
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // AixyTests.unreadable(json:)
    #[test]
    fn unreadable() {
        for json in [
            r#"{"object":"key.usage","currency":"EUR","key":{"id":"k"},"budgets":[]}"#,
            r#"{"object":"usage","currency":"USD","key":{"id":"k"},"budgets":[]}"#,
            r#"{"object":"key.usage","currency":"USD","budgets":[]}"#,
            r#"{"object":"key.usage","currency":"USD","key":{"id":"k"}}"#,
            "not json",
        ] {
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

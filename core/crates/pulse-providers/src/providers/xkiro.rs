use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Days, TimeDelta, Utc};
use pulse_model::{
    CreditAmount, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use serde::Deserialize;
use serde_json::Value;

pub struct XKiro;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::XKiro,
    display_name: "xKiro",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "xkiro",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};
const ENDPOINT: &str = "https://api.xkiro.com/v1/usage";

#[derive(Deserialize)]
struct Reply {
    object: Option<String>,
    plan: Option<String>,
    windows: Option<Vec<Window>>,
    #[serde(rename = "free_tokens")]
    free_tokens: Option<FreeTokens>,
    wallet: Option<Wallet>,
}
#[derive(Deserialize)]
struct Window {
    kind: Option<String>,
    #[serde(rename = "window_sec")]
    window_sec: Option<i64>,
    #[serde(rename = "spent_usd")]
    spent_usd: Option<Value>,
    #[serde(rename = "cap_usd")]
    cap_usd: Option<Value>,
    #[serde(rename = "resets_in_sec")]
    resets_in_sec: Option<f64>,
}
#[derive(Deserialize)]
struct FreeTokens {
    #[serde(rename = "used_today")]
    used_today: Option<f64>,
    #[serde(rename = "limit_per_day")]
    limit_per_day: Option<f64>,
}
#[derive(Deserialize)]
struct Wallet {
    #[serde(rename = "balance_usd")]
    balance_usd: Option<Value>,
}

fn whitespace(c: char) -> bool {
    c == '\t'
        || matches!(
            c as u32,
            0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
        )
}

fn money(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::String(text) => text
            .trim_matches(whitespace)
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite()),
        Value::Number(number) => number.as_f64().filter(|n| n.is_finite()),
        _ => None,
    }
}

fn kind_of_length(seconds: i64) -> Kind {
    match seconds {
        18_000 => Kind::FiveHour,
        86_400 => Kind::Daily,
        604_800 => Kind::Weekly,
        _ => Kind::Other { seconds },
    }
}

fn add_seconds(now: DateTime<Utc>, seconds: f64) -> Option<DateTime<Utc>> {
    let duration = std::time::Duration::try_from_secs_f64(seconds).ok()?;
    let delta = TimeDelta::from_std(duration).ok()?;
    now.checked_add_signed(delta)
}

fn next_midnight_utc(now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let next = now.date_naive().checked_add_days(Days::new(1))?;
    Some(next.and_hms_opt(0, 0, 0)?.and_utc())
}

fn capitalized(text: &str) -> String {
    let mut out = String::new();
    let mut start = true;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if start {
                out.extend(c.to_uppercase());
                start = false;
            } else {
                out.extend(c.to_lowercase());
            }
        } else {
            out.push(c);
            start = true;
        }
    }
    out
}

struct Reading {
    windows: Vec<UsageWindow>,
    plan: Option<String>,
    balance: Option<f64>,
}

fn reading(body: &[u8], now: DateTime<Utc>) -> Result<Reading, Unavailability> {
    let reply: Reply = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    if reply.object.as_deref() != Some("usage") {
        return Err(Unavailability::UnreadableReply);
    }
    let mut windows = vec![];
    for window in reply.windows.unwrap_or_default() {
        let Some(seconds) = window.window_sec else {
            continue;
        };
        if seconds < 3_600 || seconds % 3_600 != 0 {
            continue;
        }
        let Some(spent) = money(window.spent_usd.as_ref()).filter(|n| *n >= 0.) else {
            continue;
        };
        let Some(cap) = money(window.cap_usd.as_ref()).filter(|n| *n > 0.) else {
            continue;
        };
        let id = format!(
            "xkiro.{}",
            window.kind.unwrap_or_else(|| seconds.to_string())
        );
        let resets_at = window
            .resets_in_sec
            .filter(|s| s.is_finite() && *s >= 0.)
            .and_then(|s| add_seconds(now, s));
        let mut entry =
            UsageWindow::new(id, kind_of_length(seconds), spent / cap, seconds, resets_at);
        entry.is_exhausted = spent >= cap;
        windows.push(entry);
    }
    if let Some(free) = &reply.free_tokens {
        if let (Some(used), Some(limit)) = (free.used_today, free.limit_per_day) {
            if used.is_finite() && used >= 0. && limit.is_finite() && limit > 0. {
                let mut entry = UsageWindow::new(
                    "xkiro.free_tokens",
                    Kind::Daily,
                    used / limit,
                    86_400,
                    next_midnight_utc(now),
                );
                entry.is_exhausted = used >= limit;
                windows.push(entry);
            }
        }
    }
    let balance = reply
        .wallet
        .as_ref()
        .and_then(|wallet| money(wallet.balance_usd.as_ref()));
    if windows.is_empty() && balance.is_none() {
        return Err(Unavailability::NoLimitsReported);
    }
    windows.sort_by_key(|w| w.window_seconds);
    let plan = reply
        .plan
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(capitalized);
    Ok(Reading {
        windows,
        plan,
        balance,
    })
}

#[async_trait]
impl UsageProvider for XKiro {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let request = profile_http::bearer(ENDPOINT, key);
        let body = match ctx
            .env
            .http
            .send(request)
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused))
        {
            Ok(body) => body,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let now = ctx.env.clock.now();
        match reading(&body, now) {
            Ok(Reading {
                windows,
                plan,
                balance,
            }) => {
                let mut usage = ProviderUsage::new(ctx.account, State::Live, Some(now));
                usage.windows = windows;
                usage.plan = plan;
                usage.has_balance = balance.is_some();
                usage.credit_remaining = balance.map(|amount| CreditAmount {
                    amount,
                    currency: "USD".into(),
                });
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

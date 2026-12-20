use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    CreditAmount, Instant, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
};
use serde::Deserialize;

pub struct DeepSeek;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::DeepSeek,
    display_name: "DeepSeek",
    billing: Billing::Api,
    icon_resource: "deepseek",
    credential: Credential::ApiKey { optional: false },
    brand_colour: Some(0x4D6BFE),
    routes: &[UsageSource::ApiKey],
    sites: &[],
    setup_slug: "deepseek",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[derive(Deserialize)]
struct Reply {
    #[serde(rename = "is_available")]
    is_available: Option<bool>,
    #[serde(rename = "balance_infos")]
    balance_infos: Option<Vec<Info>>,
}
#[derive(Deserialize)]
struct Info {
    currency: Option<String>,
    #[serde(rename = "total_balance")]
    total_balance: Option<String>,
    #[serde(rename = "granted_balance")]
    granted_balance: Option<String>,
    #[serde(rename = "topped_up_balance")]
    topped_up_balance: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
struct Purse {
    currency: String,
    total: f64,
    granted: Option<f64>,
    topped_up: Option<f64>,
}

#[async_trait]
impl UsageProvider for DeepSeek {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        use Unavailability::*;
        // Swift checks the raw string's emptiness rather than trimming it.
        let Some(key) = ctx.credential.as_deref().filter(|key| !key.is_empty()) else {
            return ProviderUsage::unavailable(ctx.account, ApiKeyMissing);
        };
        let request = profile_http::bearer("https://api.deepseek.com/user/balance", key);
        let reply = match ctx.env.http.send(request).await {
            Ok(reply) => reply,
            Err(_) => return ProviderUsage::unavailable(ctx.account, Unreachable),
        };
        match reply.status {
            200 => {}
            401 | 403 => return ProviderUsage::unavailable(ctx.account, ApiKeyRefused),
            429 => return ProviderUsage::unavailable(ctx.account, RateLimited),
            _ => return ProviderUsage::unavailable(ctx.account, ServerError),
        }
        let reply: Reply = match serde_json::from_slice(&reply.body) {
            Ok(reply) => reply,
            Err(_) => return ProviderUsage::unavailable(ctx.account, UnreadableReply),
        };
        let currency = ctx
            .settings
            .get("currency")
            .and_then(|value| value.as_str());
        let Some(purse) = purse_from_reply(&reply, currency) else {
            return ProviderUsage::unavailable(ctx.account, NoLimitsReported);
        };
        let mut usage = ProviderUsage::new(ctx.account, State::Live, Some(ctx.env.clock.now()));
        usage.credit_remaining = Some(CreditAmount {
            amount: purse.total,
            currency: purse.currency,
        });
        usage.has_balance = true;
        usage.balance_exhausted = reply.is_available == Some(false);
        usage
    }
}

fn is_space(c: char) -> bool {
    // CharacterSet.whitespaces is the Zs category plus the tab.
    c == '\t'
        || (c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
            ))
}
fn money(text: Option<&str>) -> Option<f64> {
    let text = text?;
    let trimmed = text.trim_matches(is_space);
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<f64>().ok()
}
fn purse_from_info(info: &Info) -> Option<Purse> {
    let currency = info
        .currency
        .as_deref()
        .filter(|currency| !currency.is_empty())?;
    let total = money(info.total_balance.as_deref())?;
    Some(Purse {
        currency: currency.to_owned(),
        total,
        granted: money(info.granted_balance.as_deref()),
        topped_up: money(info.topped_up_balance.as_deref()),
    })
}
fn purse_from_reply(reply: &Reply, preferring: Option<&str>) -> Option<Purse> {
    let purses: Vec<Purse> = reply
        .balance_infos
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter_map(purse_from_info)
        .collect();
    if purses.is_empty() {
        return None;
    }
    if let Some(currency) = preferring {
        if let Some(chosen) = purses.iter().find(|purse| purse.currency == currency) {
            return Some(chosen.clone());
        }
    }
    purses
        .iter()
        .find(|purse| purse.total > 0.0)
        .or_else(|| purses.first())
        .cloned()
}

/// How DeepSeek's balance is turned into a ring denominator.
/// Reused by the engine once its BalanceRing moves into the core.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BalanceBasis {
    SinceTopUp,
    BalanceOnly,
    Budget,
}
#[allow(dead_code)]
impl BalanceBasis {
    pub const ALL: [Self; 3] = [Self::SinceTopUp, Self::BalanceOnly, Self::Budget];
    pub const fn raw(self) -> &'static str {
        match self {
            Self::SinceTopUp => "sinceTopUp",
            Self::BalanceOnly => "balanceOnly",
            Self::Budget => "budget",
        }
    }
}
impl Default for BalanceBasis {
    fn default() -> Self {
        Self::SinceTopUp
    }
}

/// One currency's measured balance peak, or the user's budget line.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub peak: f64,
    pub set_at: Instant,
}

/// Pure rules behind the highest balance Pulse has watched.
/// Reused by the engine once its BalanceRing moves into the core.
#[allow(dead_code)]
pub struct DeepSeekBaseline;
#[allow(dead_code)]
impl DeepSeekBaseline {
    pub fn advanced(mark: Option<Mark>, balance: f64, at: Instant) -> Mark {
        match mark {
            Some(mark) if balance <= mark.peak => mark,
            _ => Mark {
                peak: swift_max(balance, 0.0),
                set_at: at,
            },
        }
    }
    pub fn used_fraction(balance: f64, peak: f64) -> Option<f64> {
        if peak.is_nan() || peak <= 0.0 {
            return None;
        }
        Some(swift_min(swift_max((peak - balance) / peak, 0.0), 1.0))
    }
}

// Swift's max/min propagate a NaN argument; f64::max/min would discard it.
#[allow(dead_code)]
fn swift_max(x: f64, y: f64) -> f64 {
    if y >= x { y } else { x }
}
#[allow(dead_code)]
fn swift_min(x: f64, y: f64) -> f64 {
    if y < x { y } else { x }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;

    fn decode(json: &str) -> Reply {
        serde_json::from_str(json).unwrap()
    }

    // DeepSeekParsingTests.moneyIsParsedFromStrings
    #[test]
    fn money_is_parsed_from_strings() {
        let reply: Reply = serde_json::from_str(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/deepseek-balance.json"
        ))
        .unwrap();
        let purse = purse_from_reply(&reply, None).unwrap();
        assert_eq!(purse.currency, "CNY");
        assert_eq!(purse.total, 42.30);
        assert_eq!(purse.granted, Some(10.0));
        assert_eq!(purse.topped_up, Some(32.30));
    }

    // DeepSeekParsingTests.absentMoneyIsNotZero
    #[test]
    fn absent_money_is_not_zero() {
        assert_eq!(money(None), None);
        assert_eq!(money(Some("")), None);
        assert_eq!(money(Some("  ")), None);
        assert_eq!(money(Some("not a number")), None);
        assert_eq!(money(Some("0.00")), Some(0.0));
    }

    // DeepSeekParsingTests.anEntryWithoutATotalIsDropped
    #[test]
    fn entry_without_total_is_dropped() {
        let reply = decode(r#"{"is_available":true,"balance_infos":[{"currency":"CNY"}]}"#);
        assert_eq!(purse_from_reply(&reply, None), None);
    }

    // DeepSeekParsingTests.currencySelection
    #[test]
    fn currency_selection() {
        let reply: Reply = serde_json::from_str(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/deepseek-two-currencies.json"
        ))
        .unwrap();
        assert_eq!(
            purse_from_reply(&reply, None).map(|purse| purse.currency),
            Some("CNY".into())
        );
        assert_eq!(
            purse_from_reply(&reply, Some("USD")).map(|purse| purse.currency),
            Some("USD".into())
        );
        assert_eq!(
            purse_from_reply(&reply, Some("EUR")).map(|purse| purse.currency),
            Some("CNY".into())
        );
    }

    // DeepSeekParsingTests.theMarkFollowsTopUps
    #[test]
    fn the_mark_follows_top_ups() {
        let start = DateTime::from_timestamp(1_000, 0).unwrap();
        let later = DateTime::from_timestamp(2_000, 0).unwrap();
        let first = DeepSeekBaseline::advanced(None, 100.0, start);
        assert_eq!(first.peak, 100.0);
        assert_eq!(first.set_at, start);
        let spending = DeepSeekBaseline::advanced(Some(first.clone()), 42.30, later);
        assert_eq!(spending, first);
        let level = DeepSeekBaseline::advanced(Some(spending.clone()), 100.0, later);
        assert_eq!(level, spending);
        let topped_up = DeepSeekBaseline::advanced(Some(spending), 150.0, later);
        assert_eq!(topped_up.peak, 150.0);
        assert_eq!(topped_up.set_at, later);
    }

    // DeepSeekParsingTests.theMarkNeverGoesBelowZero
    #[test]
    fn the_mark_never_goes_below_zero() {
        let mark = DeepSeekBaseline::advanced(None, -5.0, DateTime::from_timestamp(0, 0).unwrap());
        assert_eq!(mark.peak, 0.0);
        assert_eq!(DeepSeekBaseline::used_fraction(-5.0, 0.0), None);
    }

    // DeepSeekParsingTests.sinceTopUpMeasuresAgainstTheObservedPeak,
    // theMarkNeverGoesBelowZero, aNonFiniteBudgetIsNotADenominator
    #[test]
    fn used_fraction_bounds_and_nonpositive_peak() {
        assert_eq!(DeepSeekBaseline::used_fraction(42.30, 0.0), None);
        assert_eq!(DeepSeekBaseline::used_fraction(42.30, -10.0), None);
        assert_eq!(DeepSeekBaseline::used_fraction(42.30, f64::NAN), None);
        let normal = DeepSeekBaseline::used_fraction(42.30, 100.0).unwrap();
        assert!((normal - (100.0 - 42.30) / 100.0).abs() < 1e-12);
        assert_eq!(DeepSeekBaseline::used_fraction(100.0, 100.0), Some(0.0));
        assert_eq!(DeepSeekBaseline::used_fraction(150.0, 100.0), Some(0.0));
        assert_eq!(DeepSeekBaseline::used_fraction(0.0, 100.0), Some(1.0));
        assert_eq!(DeepSeekBaseline::used_fraction(-10.0, 100.0), Some(1.0));
    }

    // BalanceBasis from DeepSeekBalanceBasis.swift
    #[test]
    fn balance_basis_values_and_default() {
        assert_eq!(
            BalanceBasis::ALL.map(BalanceBasis::raw),
            ["sinceTopUp", "balanceOnly", "budget"]
        );
        assert_eq!(BalanceBasis::default(), BalanceBasis::SinceTopUp);
    }
}

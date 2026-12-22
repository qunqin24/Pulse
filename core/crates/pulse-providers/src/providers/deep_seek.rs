use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, CreditAmount, Instant, ProviderId, ProviderUsage, State, Unavailability,
    UsageRoute, UsageSource,
};
use pulse_platform::Request;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

pub struct DeepSeek;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::DeepSeek,
    display_name: "DeepSeek",
    billing: Billing::Api,
    icon_resource: "deepseek",
    credential: Credential::ApiKey { optional: true },
    brand_colour: Some(0x4D6BFE),
    routes: &[
        UsageSource::Automatic,
        UsageSource::ApiKey,
        UsageSource::BrowserSession,
    ],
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

#[derive(Deserialize)]
struct ConsoleEnvelope<Body> {
    code: Option<i64>,
    data: Option<ConsoleInner<Body>>,
}

#[derive(Deserialize)]
struct ConsoleInner<Body> {
    #[serde(rename = "biz_code")]
    biz_code: Option<i64>,
    #[serde(rename = "biz_data")]
    biz_data: Option<Body>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Figure {
    value: Option<f64>,
}

impl<'de> Deserialize<'de> for Figure {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let read = match &value {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.trim_matches(is_space).parse::<f64>().ok(),
            _ => None,
        };
        Ok(Self {
            value: read.filter(|number| number.is_finite() && number.abs() < 1e15),
        })
    }
}

#[derive(Deserialize)]
struct Summary {
    #[serde(rename = "normal_wallets")]
    normal_wallets: Option<Vec<Wallet>>,
    #[serde(rename = "bonus_wallets")]
    bonus_wallets: Option<Vec<Wallet>>,
}

#[derive(Deserialize)]
struct Wallet {
    balance: Option<Figure>,
    currency: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConsoleFailure {
    SignedOut,
    Failed,
}

fn outcome<Body>(envelope: ConsoleEnvelope<Body>) -> Result<Body, ConsoleFailure> {
    if let Some(code) = envelope.code {
        if code != 0 {
            return Err(if (40_000..40_100).contains(&code) {
                ConsoleFailure::SignedOut
            } else {
                ConsoleFailure::Failed
            });
        }
    }
    let Some(data) = envelope.data else {
        return Err(ConsoleFailure::Failed);
    };
    if data.biz_code.unwrap_or(0) != 0 {
        return Err(ConsoleFailure::Failed);
    }
    data.biz_data.ok_or(ConsoleFailure::Failed)
}

fn figure_text(amount: Option<f64>) -> Option<String> {
    amount.map(|amount| format!("{amount:.2}"))
}

fn reply_from_summary(summary: &Summary) -> Reply {
    let mut order: Vec<String> = Vec::new();
    let mut topped: HashMap<String, f64> = HashMap::new();
    let mut granted: HashMap<String, f64> = HashMap::new();
    for (wallets, is_bonus) in [
        (summary.normal_wallets.as_deref(), false),
        (summary.bonus_wallets.as_deref(), true),
    ] {
        for wallet in wallets.unwrap_or(&[]) {
            let Some(currency) = wallet.currency.as_deref() else {
                continue;
            };
            if currency.is_empty() {
                continue;
            }
            let Some(amount) = wallet.balance.and_then(|balance| balance.value) else {
                continue;
            };
            if !order.iter().any(|known| known == currency) {
                order.push(currency.to_owned());
            }
            let target = if is_bonus { &mut granted } else { &mut topped };
            *target.entry(currency.to_owned()).or_insert(0.0) += amount;
        }
    }
    Reply {
        is_available: None,
        balance_infos: Some(
            order
                .into_iter()
                .map(|currency| {
                    let topped_amount = topped.get(&currency).copied();
                    let granted_amount = granted.get(&currency).copied();
                    Info {
                        currency: Some(currency.clone()),
                        total_balance: figure_text(Some(
                            topped_amount.unwrap_or(0.0) + granted_amount.unwrap_or(0.0),
                        )),
                        granted_balance: figure_text(granted_amount),
                        topped_up_balance: figure_text(topped_amount),
                    }
                })
                .collect(),
        ),
    }
}

async fn console_get<Body: DeserializeOwned>(
    ctx: &FetchContext<'_>,
    path: &str,
    token: &str,
) -> Result<Body, ConsoleFailure> {
    let mut request = Request::get(format!("https://platform.deepseek.com{path}"));
    request.timeout = Duration::from_secs(20);
    request
        .headers
        .insert("Authorization".into(), format!("Bearer {token}"));
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    let reply = ctx
        .env
        .http
        .send(request)
        .await
        .map_err(|_| ConsoleFailure::Failed)?;
    match reply.status {
        200 => {}
        401 => return Err(ConsoleFailure::SignedOut),
        _ => return Err(ConsoleFailure::Failed),
    }
    let envelope: ConsoleEnvelope<Body> =
        serde_json::from_slice(&reply.body).map_err(|_| ConsoleFailure::Failed)?;
    outcome(envelope)
}

async fn console_balance(ctx: &FetchContext<'_>, token: &str) -> Result<Reply, ConsoleFailure> {
    let summary: Summary = console_get(ctx, "/api/v0/users/get_user_summary", token).await?;
    Ok(reply_from_summary(&summary))
}

enum ConsoleBalance {
    Read(Box<ProviderUsage>),
    SignedOut,
    None,
}

fn reading(
    reply: Reply,
    account: AccountKey,
    currency: Option<&str>,
    now: Instant,
) -> ProviderUsage {
    let Some(purse) = purse_from_reply(&reply, currency) else {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    };
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.credit_remaining = Some(CreditAmount {
        amount: purse.total,
        currency: purse.currency,
    });
    usage.has_balance = true;
    usage.balance_exhausted = reply.is_available == Some(false);
    usage
}

async fn from_console(
    ctx: &FetchContext<'_>,
    token: Option<&str>,
    currency: Option<&str>,
) -> ConsoleBalance {
    let Some(token) = token.filter(|token| !token.is_empty()) else {
        return ConsoleBalance::None;
    };
    match console_balance(ctx, token).await {
        Ok(reply) => {
            let mut usage = reading(reply, ctx.account.clone(), currency, ctx.env.clock.now());
            if !matches!(usage.state, State::Live) {
                return ConsoleBalance::None;
            }
            usage.origin = Some(UsageRoute::WebSession);
            ConsoleBalance::Read(Box::new(usage))
        }
        Err(ConsoleFailure::SignedOut) => ConsoleBalance::SignedOut,
        Err(ConsoleFailure::Failed) => ConsoleBalance::None,
    }
}

async fn fetch_kw(ctx: &FetchContext<'_>, key: &str, currency: Option<&str>) -> ProviderUsage {
    let request = profile_http::bearer("https://api.deepseek.com/user/balance", key);
    let reply = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(_) => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::Unreachable);
        }
    };
    match reply.status {
        200 => {}
        401 | 403 => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyRefused);
        }
        429 => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::RateLimited);
        }
        _ => {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ServerError);
        }
    }
    let decoded: Reply = match serde_json::from_slice(&reply.body) {
        Ok(reply) => reply,
        Err(_) => {
            return ProviderUsage::unavailable(
                ctx.account.clone(),
                Unavailability::UnreadableReply,
            );
        }
    };
    reading(decoded, ctx.account.clone(), currency, ctx.env.clock.now())
}

async fn fetch_service(ctx: &FetchContext<'_>) -> ProviderUsage {
    let currency = ctx
        .settings
        .get("currency")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if ctx.source == UsageSource::BrowserSession {
        let Some(token) = ctx.credential.as_deref().filter(|token| !token.is_empty()) else {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::SessionMissing);
        };
        return match from_console(ctx, Some(token), currency.as_deref()).await {
            ConsoleBalance::Read(usage) => *usage,
            ConsoleBalance::SignedOut => {
                ProviderUsage::unavailable(ctx.account.clone(), Unavailability::SessionExpired)
            }
            ConsoleBalance::None => {
                ProviderUsage::unavailable(ctx.account.clone(), Unavailability::Unreachable)
            }
        };
    }
    let console_token = ctx.settings.get("console").and_then(Value::as_str);
    let Some(key) = ctx
        .credential
        .as_deref()
        .filter(|key| !key.is_empty())
        .map(str::to_owned)
    else {
        if ctx.source == UsageSource::ApiKey {
            return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyMissing);
        }
        return match from_console(ctx, console_token, currency.as_deref()).await {
            ConsoleBalance::Read(usage) => *usage,
            ConsoleBalance::SignedOut => {
                ProviderUsage::unavailable(ctx.account.clone(), Unavailability::SessionExpired)
            }
            ConsoleBalance::None => {
                ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyMissing)
            }
        };
    };
    let keyed = fetch_kw(ctx, &key, currency.as_deref()).await;
    if ctx.source == UsageSource::Automatic
        && let State::Unavailable { reason } = keyed.state
        && [
            Unavailability::ApiKeyRefused,
            Unavailability::Unreachable,
            Unavailability::ServerError,
            Unavailability::UnreadableReply,
        ]
        .contains(&reason)
        && let ConsoleBalance::Read(console) =
            from_console(ctx, console_token, currency.as_deref()).await
    {
        return *console;
    }
    keyed
}

#[async_trait]
impl UsageProvider for DeepSeek {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        fetch_service(&ctx).await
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BalanceBasis {
    #[default]
    SinceTopUp,
    BalanceOnly,
    Budget,
}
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

/// One currency's measured balance peak.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub peak: f64,
    pub set_at: Instant,
}

/// Pure rules behind the highest balance Pulse has watched.
/// Reused by the engine once its BalanceRing moves into the core.
pub struct DeepSeekBaseline;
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
fn swift_max(x: f64, y: f64) -> f64 {
    if y >= x { y } else { x }
}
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

    // DeepSeekConsoleTests.envelope
    #[test]
    fn console_envelope() {
        type Envelope = ConsoleEnvelope<Summary>;
        let missing: Envelope =
            serde_json::from_str(r#"{"code":40002,"msg":"Missing Token","data":null}"#).unwrap();
        assert_eq!(outcome(missing).err(), Some(ConsoleFailure::SignedOut));
        let invalid: Envelope = serde_json::from_str(
            r#"{"code":40003,"msg":"Authorization Failed (invalid token)","data":null}"#,
        )
        .unwrap();
        assert_eq!(outcome(invalid).err(), Some(ConsoleFailure::SignedOut));
        let broken: Envelope =
            serde_json::from_str(r#"{"code":50000,"msg":"x","data":null}"#).unwrap();
        assert_eq!(outcome(broken).err(), Some(ConsoleFailure::Failed));
        let refused_biz: Envelope =
            serde_json::from_str(r#"{"code":0,"data":{"biz_code":1,"biz_data":null}}"#).unwrap();
        assert_eq!(outcome(refused_biz).err(), Some(ConsoleFailure::Failed));
        let fine: Envelope = serde_json::from_str(
            r#"{"code":0,"data":{"biz_code":0,"biz_data":{"normal_wallets":[],"bonus_wallets":[]}}}"#,
        )
        .unwrap();
        assert!(outcome(fine).is_ok());
    }

    // DeepSeekConsoleTests.wallets
    #[test]
    fn console_wallets() {
        let summary: Summary = serde_json::from_str(
            r#"{"current_token":0,"monthly_usage":0,"total_usage":0,
             "normal_wallets":[{"balance":"8.15","currency":"CNY","token_estimation":"1"}],
             "bonus_wallets":[{"balance":"5.97","currency":"CNY","token_estimation":"1"},{"balance":"1","currency":"USD"}],
             "total_costs":[{"currency":"CNY","amount":"132.97"}]}"#,
        )
        .unwrap();
        let reply = reply_from_summary(&summary);
        assert_eq!(reply.is_available, None);
        let cny = purse_from_reply(&reply, Some("CNY")).unwrap();
        assert!((cny.total - 14.12).abs() < 1e-9);
        assert_eq!(cny.topped_up, Some(8.15));
        assert_eq!(cny.granted, Some(5.97));
        let usd = purse_from_reply(&reply, Some("USD")).unwrap();
        assert_eq!(usd.total, 1.0);
        assert_eq!(usd.topped_up, None);

        let blank: Summary = serde_json::from_str(
            r#"{"normal_wallets":[{"balance":null,"currency":"CNY"}],"bonus_wallets":[]}"#,
        )
        .unwrap();
        let reply = reply_from_summary(&blank);
        assert_eq!(purse_from_reply(&reply, None), None);
    }
}

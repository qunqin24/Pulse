use crate::{Instant, swift_date};
use pulse_platform::{Env, Request, Storage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};

pub type Rates = BTreeMap<String, f64>;
#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DisplayCurrency {
    #[default]
    Usd,
    Cny,
    Hkd,
    Twd,
    Jpy,
    Krw,
    Rub,
}
impl DisplayCurrency {
    pub const ALL: [Self; 7] = [
        Self::Usd,
        Self::Cny,
        Self::Hkd,
        Self::Twd,
        Self::Jpy,
        Self::Krw,
        Self::Rub,
    ];
    pub fn with_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|known| known.code() == code)
    }
    /// The English name, which is translated like any other text.
    pub fn name(self) -> &'static str {
        match self {
            Self::Usd => "US dollar",
            Self::Cny => "Chinese yuan",
            Self::Hkd => "Hong Kong dollar",
            Self::Twd => "New Taiwan dollar",
            Self::Jpy => "Japanese yen",
            Self::Krw => "South Korean won",
            Self::Rub => "Russian rouble",
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Self::Usd => "USD",
            Self::Cny => "CNY",
            Self::Hkd => "HKD",
            Self::Twd => "TWD",
            Self::Jpy => "JPY",
            Self::Krw => "KRW",
            Self::Rub => "RUB",
        }
    }
}
#[derive(Clone, Default)]
pub struct Money {
    pub currency: DisplayCurrency,
    pub rates: Rates,
    pub manual: Rates,
}
impl Money {
    pub fn rate(&self, code: &str) -> Option<f64> {
        if code == "USD" {
            return Some(1.);
        }
        [&self.manual, &self.rates]
            .into_iter()
            .filter_map(|t| t.get(code).copied())
            .find(|n| n.is_finite() && *n > 0.)
    }
    /// Only for estimates. Reported balances retain their original currency.
    pub fn converted(&self, usd: f64) -> (f64, &'static str) {
        let code = self.currency.code();
        self.rate(code).map_or((usd, "USD"), |r| (usd * r, code))
    }
    pub fn has_cents(code: &str) -> bool {
        !matches!(code, "JPY" | "KRW")
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExchangeRates {
    #[serde(with = "swift_date")]
    pub updated_at: Instant,
    #[serde(with = "swift_date")]
    pub next_update_at: Instant,
    #[serde(with = "swift_date")]
    pub fetched_at: Instant,
    pub rates: Rates,
}
impl ExchangeRates {
    pub const FILE: &'static str = "exchange-rates.json";
    pub fn load(storage: &dyn Storage) -> Option<Self> {
        serde_json::from_slice(&storage.load(Self::FILE)?).ok()
    }
    pub fn parse(bytes: &[u8], fetched_at: Instant) -> Option<Self> {
        let v: Value = serde_json::from_slice(bytes).ok()?;
        if v.get("result")? != "success" || v.get("base_code")? != "USD" {
            return None;
        }
        let table = v.get("rates")?;
        let rates: Rates = ["CNY", "HKD", "TWD", "JPY", "KRW", "RUB"]
            .into_iter()
            .filter_map(|k| {
                let n = crate::prices::number(table.get(k)?)?;
                (n > 0. && n.is_finite()).then(|| (k.to_owned(), n))
            })
            .collect();
        if rates.is_empty() {
            return None;
        }
        Some(Self {
            updated_at: swift_date::unix(crate::prices::number(v.get("time_last_update_unix")?)?)?,
            next_update_at: swift_date::unix(crate::prices::number(
                v.get("time_next_update_unix")?,
            )?)?,
            fetched_at,
            rates,
        })
    }
    pub fn is_due(&self, now: Instant) -> bool {
        now >= self.next_update_at && (now - self.fetched_at).num_seconds() >= 3600
    }
}

#[derive(Default)]
pub struct ExchangeRateKeeper {
    pub kept: Option<ExchangeRates>,
    last_attempt: Option<Instant>,
}
impl ExchangeRateKeeper {
    pub async fn refresh(&mut self, env: &Env, currency: DisplayCurrency) {
        if self.kept.is_none() {
            self.kept = ExchangeRates::load(env.storage.as_ref());
        }
        let now = env.clock.now();
        if currency == DisplayCurrency::Usd
            || self.kept.as_ref().is_some_and(|k| !k.is_due(now))
            || self
                .last_attempt
                .is_some_and(|at| (now - at).num_seconds() < 1200)
        {
            return;
        }
        self.last_attempt = Some(now);
        let mut request = Request::get("https://open.er-api.com/v6/latest/USD");
        request.timeout = Duration::from_secs(20);
        let Ok(response) = env.http.send(request).await else {
            return;
        };
        if response.status != 200 {
            return;
        }
        if let Some(rates) = ExchangeRates::parse(&response.body, now) {
            if let Ok(data) = serde_json::to_vec(&rates) {
                env.storage.save(ExchangeRates::FILE, Some(data));
            }
            self.kept = Some(rates);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // ExchangeRatesTests.parsesSuccess, refusesOthers, roundTrip
    #[test]
    fn rates() {
        let at = Instant::from_timestamp(1792030000, 0).unwrap();
        let data=br#"{"result":"success","time_last_update_unix":1792022551,"time_next_update_unix":1792109501,"base_code":"USD","rates":{"USD":1,"AED":3.6725,"CNY":6.706494,"HKD":7.848465,"TWD":32.207621,"JPY":158.305497,"KRW":1339.811585,"RUB":83.931439}}"#;
        let stored = ExchangeRates::parse(data, at).unwrap();
        assert_eq!(stored.updated_at.timestamp(), 1792022551);
        assert_eq!(stored.next_update_at.timestamp(), 1792109501);
        assert_eq!(stored.fetched_at, at);
        assert_eq!(
            stored.rates,
            Rates::from([
                ("CNY".into(), 6.706494),
                ("HKD".into(), 7.848465),
                ("TWD".into(), 32.207621),
                ("JPY".into(), 158.305497),
                ("KRW".into(), 1339.811585),
                ("RUB".into(), 83.931439)
            ])
        );
        for invalid in [
            r#"{"result":"error","error-type":"unsupported-code"}"#,
            r#"{"result":"success","base_code":"EUR","time_last_update_unix":1,"time_next_update_unix":2,"rates":{"CNY":7.8}}"#,
            r#"{"result":"success","base_code":"USD","time_last_update_unix":1,"time_next_update_unix":2,"rates":{"AED":3.67}}"#,
            "not json",
        ] {
            assert!(ExchangeRates::parse(invalid.as_bytes(), at).is_none());
        }
        let storage = pulse_platform::replay::MemoryStorage::default();
        storage.save(
            ExchangeRates::FILE,
            Some(serde_json::to_vec(&stored).unwrap()),
        );
        assert!(ExchangeRates::load(&storage) == Some(stored));
    }
    // MoneyTests.noRateStaysInDollars, convertsAtTheRate, typedRateWins
    #[test]
    fn conversion() {
        let mut money = Money {
            currency: DisplayCurrency::Cny,
            ..Default::default()
        };
        assert_eq!(money.converted(10.), (10., "USD"));
        money.rates.insert("CNY".into(), 7.);
        assert_eq!(money.converted(10.), (70., "CNY"));
        money.manual.insert("CNY".into(), 7.5);
        assert_eq!(money.rate("CNY"), Some(7.5));
        money.manual.insert("CNY".into(), 0.);
        assert_eq!(money.rate("CNY"), Some(7.));
        for n in [-1., f64::INFINITY] {
            money.rates.insert("CNY".into(), n);
            assert_eq!(money.rate("CNY"), None);
        }
        assert_eq!(money.rate("USD"), Some(1.));
    }
}

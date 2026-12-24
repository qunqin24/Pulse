//! The day's exchange rates. Asked for only while estimates are shown in a
//! currency other than the US dollar.
use super::{Core, lock};
use crate::{options, view::Teller};
use pulse_engine::money::{DisplayCurrency, ExchangeRates, Money};
use pulse_model::Instant;
use pulse_native::settings::Settings;
use pulse_platform::Storage;
use std::sync::{Arc, Mutex};

/// Seconds between two looks. The keeper itself decides whether the source is
/// asked, which is at most once after each of its daily updates.
const LOOK_EVERY: i64 = 20 * 60;

pub struct Rates {
    kept: Option<ExchangeRates>,
    looked: Option<(Instant, DisplayCurrency)>,
    /// What the last look brought, until the loop takes it.
    found: Arc<Mutex<Option<ExchangeRates>>>,
}

impl Rates {
    /// What an earlier day brought is used until there is something newer.
    pub fn load(storage: &dyn Storage) -> Self {
        Self {
            kept: ExchangeRates::load(storage),
            looked: None,
            found: Arc::default(),
        }
    }

    pub fn money(&self, settings: &Settings) -> Money {
        Money {
            currency: options::currency(settings),
            rates: self
                .kept
                .as_ref()
                .map(|kept| kept.rates.clone())
                .unwrap_or_default(),
            manual: settings.own_rates.clone(),
        }
    }

    pub fn of_the_day(&self, teller: &Teller) -> Option<(&pulse_engine::money::Rates, String)> {
        let kept = self.kept.as_ref()?;
        Some((&kept.rates, teller.date(kept.updated_at)))
    }
}

impl Core {
    pub(super) fn watch_rates(&mut self) {
        if let Some(found) = lock(&self.rates.found).take() {
            self.rates.kept = Some(found);
        }
        let currency = options::currency(&self.backend.settings());
        let now = self.clock.now();
        let due = self.rates.looked.is_none_or(|(at, before)| {
            before != currency || (now - at).num_seconds().abs() >= LOOK_EVERY
        });
        if currency == DisplayCurrency::Usd || !due {
            return;
        }
        self.rates.looked = Some((now, currency));
        let read = self.backend.clone().rates(currency);
        let (found, done) = (self.rates.found.clone(), self.done.clone());
        tokio::spawn(async move {
            if let Some(rates) = read.await {
                *lock(&found) = Some(rates);
                done.notify_one();
            }
        });
    }
}

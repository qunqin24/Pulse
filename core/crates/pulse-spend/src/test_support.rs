//! Made-up ledgers for the tests of the summaries.
use crate::{Ledgers, SpendAgent};
use pulse_engine::{
    Instant, ModelPrice, PriceTable, TokenTally,
    usage_ledger::{
        Buckets, LedgerCalendar, LedgerDay, LedgerSlot, ReplyTiming, SlotTimings, UsageLedger,
        UsageLedgerReader,
    },
};
use std::{collections::BTreeMap, sync::Arc};

pub const UTC: LedgerCalendar = LedgerCalendar::utc();

/// 14 September 2026, noon.
pub fn now() -> Instant {
    Instant::from_timestamp(1_789_387_200, 0).unwrap()
}

pub fn today() -> Instant {
    UTC.start_of_day(now())
}

pub fn at(days_ago: i64, hour: i64) -> Instant {
    today() + chrono::TimeDelta::hours(hour - 24 * days_ago)
}

pub fn tally(input: i64, cache_write: i64, cache_read: i64, output: i64) -> TokenTally {
    TokenTally {
        input,
        cache_write,
        cache_read,
        output,
        ..TokenTally::default()
    }
}

pub fn input(input: i64) -> TokenTally {
    tally(input, 0, 0, 0)
}

pub fn counts(models: &[(&str, i64)]) -> BTreeMap<String, i64> {
    models.iter().map(|(id, n)| ((*id).into(), *n)).collect()
}

pub fn kinds(models: &[(&str, TokenTally)]) -> BTreeMap<String, TokenTally> {
    models
        .iter()
        .map(|(id, t)| ((*id).into(), t.clone()))
        .collect()
}

pub fn names(models: &[(&str, &str)]) -> BTreeMap<String, String> {
    models
        .iter()
        .map(|(id, name)| ((*id).into(), (*name).into()))
        .collect()
}

/// A day of one model "m".
pub fn day(days_ago: i64, tokens: i64, cost: f64) -> LedgerDay {
    LedgerDay::new(at(days_ago, 0), tokens, cost, 0, counts(&[("m", tokens)]))
}

pub fn slot(start: Instant, tokens: i64, cost: f64) -> LedgerSlot {
    LedgerSlot::new(start, tokens, cost)
}

pub fn ledger(days: Vec<LedgerDay>) -> UsageLedger {
    UsageLedger {
        earliest: days.iter().map(|day| day.date).min(),
        days,
        ..UsageLedger::empty()
    }
}

pub fn ledgers(held: impl IntoIterator<Item = (SpendAgent, UsageLedger)>) -> Ledgers {
    held.into_iter()
        .map(|(agent, ledger)| (agent, Arc::new(ledger)))
        .collect()
}

pub fn price(name: &str, rates: [f64; 2], cache: Option<[f64; 2]>) -> ModelPrice {
    ModelPrice {
        input: rates[0],
        output: rates[1],
        cache_read: cache.map(|rates| rates[0]),
        cache_write: cache.map(|rates| rates[1]),
        name: Some(name.into()),
        tiers: None,
    }
}

type Entry<'a> = (Instant, &'a str, TokenTally, Option<ReplyTiming>);

/// As a reader makes it: quarter-hours of each model, then priced.
pub fn priced(entries: &[Entry<'_>], prices: &PriceTable, calendar: LedgerCalendar) -> UsageLedger {
    let mut buckets = Buckets::new();
    let mut timings = SlotTimings::new();
    for (at, model, tally, timing) in entries {
        let key = calendar.slot_key(*at);
        let held = buckets
            .entry(key.clone())
            .or_default()
            .entry((*model).into())
            .or_default();
        *held = held.clone() + tally.clone();
        if let Some(timing) = timing {
            let held = timings
                .entry(key)
                .or_default()
                .entry((*model).into())
                .or_default();
            *held = held.add(timing);
        }
    }
    UsageLedgerReader::price(&buckets, prices, calendar, None, &timings)
}

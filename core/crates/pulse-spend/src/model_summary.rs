//! One model over a stretch of days: Swift's `ModelSpendSummary.swift`. Its
//! kinds and hours are its own, never the day's or the agent's.
use crate::{Bounds, DayColumn, DayFigures, Ledgers, SpendAgent};
use chrono::TimeDelta;
use pulse_engine::{
    Instant, TokenCost, TokenTally,
    usage_ledger::{LedgerCalendar, ReplyTiming, TokenCountSum, UsageLedger},
};
use std::collections::{BTreeMap, BTreeSet};

/// Replies a point of the trend needs before it shows a speed.
pub const FEWEST_TIMED_PER_POINT: i64 = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct ModelDay {
    pub date: Instant,
    pub tokens: i64,
    /// None when the kinds do not account for the tokens.
    pub tally: Option<TokenTally>,
    pub cost: Option<TokenCost>,
    pub unpriced_tokens: i64,
    pub unclassified_tokens: i64,
}

impl ModelDay {
    pub fn classified_tally(&self) -> Option<&TokenTally> {
        self.tally
            .as_ref()
            .filter(|_| !(self.tokens > 0 && self.unclassified_tokens == self.tokens))
    }
}

impl DayFigures for ModelDay {
    fn date(&self) -> Instant {
        self.date
    }
    fn count(&self, column: DayColumn) -> Option<i64> {
        match column {
            DayColumn::Fresh => self.classified_tally().map(TokenTally::fresh),
            DayColumn::CacheRead => self.classified_tally().map(|tally| tally.cache_read),
            DayColumn::Output => self.classified_tally().map(|tally| tally.output),
            DayColumn::Unclassified => self.tally.as_ref().map(|_| self.unclassified_tokens),
            DayColumn::Total => Some(self.tokens),
            DayColumn::Date | DayColumn::Cost => None,
        }
    }
    fn money(&self) -> Option<f64> {
        self.cost.map(TokenCost::total)
    }
    fn unpriced(&self) -> i64 {
        self.unpriced_tokens
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelAgent {
    pub agent: SpendAgent,
    pub tokens: i64,
    pub cost: Option<f64>,
    pub unpriced_tokens: i64,
}

/// One day, or one hour. None where nothing was measured.
#[derive(Clone, Debug, PartialEq)]
pub struct TrendPoint {
    pub start: Instant,
    pub tokens: Option<i64>,
    pub cache_hit_rate: Option<f64>,
    pub tokens_per_second: Option<f64>,
    pub first_token: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelSpendSummary {
    pub name: String,
    /// Every id the name has had in the whole history: a price set for the
    /// model is for all of them, whichever span is looked at.
    pub raw_ids: BTreeSet<String>,
    pub uses_custom_price: bool,
    pub tokens: i64,
    pub tally: Option<TokenTally>,
    pub unclassified_tokens: i64,
    pub days: Vec<ModelDay>,
    pub agents: Vec<ModelAgent>,
    /// None unless every agent's hours add up to its days.
    pub hours: Option<BTreeMap<u32, i64>>,
    /// The part with a price. None when there is none.
    pub cost: Option<TokenCost>,
    pub unpriced_tokens: i64,
    pub has_aggregate_timing: bool,
    pub has_partial_counts: bool,
    pub trend: Vec<TrendPoint>,
    pub trend_is_hourly: bool,
    pub average_speed: Option<f64>,
    pub average_first_token: Option<f64>,
    pub cache_hit_rate: Option<f64>,
}

/// The kinds and the tokens without one are the whole count.
pub fn accounts_for_all(
    tally: Option<&TokenTally>,
    unclassified: Option<i64>,
    tokens: i64,
) -> bool {
    let unclassified = unclassified.unwrap_or_default();
    match tally {
        Some(tally) => tally.accounts_for(tokens, unclassified),
        None => TokenTally::default().accounts_for(tokens, unclassified),
    }
}

pub fn speed(timing: Option<&ReplyTiming>, fewest: i64) -> Option<f64> {
    timing
        .filter(|timing| timing.replies >= fewest && timing.seconds > 0.)
        .map(|timing| timing.output_tokens as f64 / timing.seconds)
}

pub fn first_token(timing: Option<&ReplyTiming>, fewest: i64) -> Option<f64> {
    timing
        .filter(|timing| timing.first_token_turns >= fewest.max(1))
        .map(|timing| timing.first_token_seconds / timing.first_token_turns as f64)
}

pub fn cache_hit_rate(tally: Option<&TokenTally>) -> Option<f64> {
    let tally = tally.filter(|tally| !tally.reports_no_cache())?;
    let input = TokenTally::checked_sum(&[tally.input, tally.cache_write, tally.cache_read])?;
    (input > 0).then_some(tally.cache_read as f64 / input as f64)
}

fn time(sums: &mut BTreeMap<Instant, ReplyTiming>, at: Instant, timing: &ReplyTiming) {
    let held = sums.entry(at).or_default();
    *held = held.add(timing);
}

#[derive(Default)]
struct DaySum {
    tokens: i64,
    tally: TokenTally,
    tally_is_broken: bool,
    cost: Option<TokenCost>,
    unpriced: i64,
    unclassified: i64,
}

#[derive(Default)]
struct AgentSum {
    tokens: i64,
    cost: Option<TokenCost>,
    unpriced: i64,
}

fn pay(total: &mut Option<TokenCost>, cost: TokenCost) {
    *total = Some(total.unwrap_or_default() + cost);
}

/// What the trend is drawn from.
#[derive(Default)]
struct Trend {
    day_timing: BTreeMap<Instant, ReplyTiming>,
    hour_timing: BTreeMap<Instant, ReplyTiming>,
    hour_tally: BTreeMap<Instant, TokenTally>,
    /// Days whose cache reads a source does not report, or not all of them.
    cache_unvouched: BTreeSet<Instant>,
}

impl ModelSpendSummary {
    pub fn is_empty(&self) -> bool {
        self.tokens == 0
    }

    pub fn active_days(&self) -> usize {
        self.days.iter().filter(|day| day.tokens > 0).count()
    }

    pub fn busiest_day(&self) -> Option<&ModelDay> {
        self.days.iter().rev().max_by_key(|day| day.tokens)
    }

    #[allow(clippy::too_many_lines)]
    pub fn of(
        ledgers: &Ledgers,
        name: &str,
        bounds: Bounds,
        now: Instant,
        calendar: LedgerCalendar,
        custom: &BTreeSet<String>,
    ) -> Self {
        let today = calendar.start_of_day(now);
        let mut summary = Self {
            name: name.to_owned(),
            ..Self::default()
        };
        let mut days: BTreeMap<Instant, DaySum> = BTreeMap::new();
        let mut agents: BTreeMap<SpendAgent, AgentSum> = BTreeMap::new();
        let mut hours: BTreeMap<u32, i64> = BTreeMap::new();
        let mut trend = Trend::default();
        let mut tally = TokenTally::default();
        let mut unclassified_total = 0;
        let mut tally_complete = true;
        let mut hours_complete = true;
        let mut counted = TokenCountSum::default();
        let mut modeled = TokenCountSum::default();
        let mut timed = TokenCountSum::default();

        for (&agent, ledger) in ledgers {
            if !ledger.origin.supports_token_spend() {
                continue;
            }
            let is_this = |id: &str| ledger.model_names.get(id).map_or(id, String::as_str) == name;
            // Compared agent by agent, day by day and id by id: totals alone
            // would let one agent's surplus hide what another one lacks.
            let mut by_day: BTreeMap<(Instant, &str), i64> = BTreeMap::new();
            let mut by_slot: BTreeMap<(Instant, &str), i64> = BTreeMap::new();

            for day in &ledger.days {
                let mine = || {
                    day.models
                        .iter()
                        .filter(|(id, tokens)| **tokens > 0 && is_this(id))
                };
                summary.raw_ids.extend(mine().map(|(id, _)| id.clone()));
                // The same days as the page of all models, also when another
                // model's tokens are what no longer fits.
                if !bounds.contain(day.date) || !counted.add(Some(day.tokens)) {
                    continue;
                }
                for (id, &tokens) in mine() {
                    if !modeled.add(Some(tokens)) {
                        continue;
                    }
                    summary.has_aggregate_timing |= ledger.has_aggregate_timing;
                    summary.has_partial_counts |= ledger.has_partial_counts;
                    let sum = days.entry(day.date).or_default();
                    let own = agents.entry(agent).or_default();
                    sum.tokens += tokens;
                    own.tokens += tokens;
                    *by_day.entry((day.date, id)).or_insert(0) += tokens;

                    let split = day.model_tallies.get(id);
                    let without_kind = day.model_unclassified_tokens.get(id).copied();
                    let whole = accounts_for_all(split, without_kind, tokens);
                    let unclassified = without_kind.unwrap_or_default();
                    if !ledger.reports_cache_reads
                        || ledger.has_partial_counts
                        || split.is_none()
                        || unclassified != 0
                    {
                        trend.cache_unvouched.insert(day.date);
                    }

                    let empty = TokenTally::default();
                    let split = split.unwrap_or(&empty);
                    match (sum.tally.checked_add(split), tally.checked_add(split)) {
                        (Some(in_day), Some(in_all)) if whole => {
                            sum.tally = in_day;
                            tally = in_all;
                            sum.unclassified += unclassified;
                            unclassified_total += unclassified;
                        }
                        _ => {
                            tally_complete = false;
                            sum.tally_is_broken = true;
                        }
                    }

                    let cost = day.model_costs.get(id).filter(|_| whole);
                    if let Some(&cost) = cost {
                        pay(&mut sum.cost, cost);
                        pay(&mut own.cost, cost);
                        pay(&mut summary.cost, cost);
                    }
                    // Counted, and never made into a zero.
                    let unpriced = if cost.is_some() { unclassified } else { tokens };
                    sum.unpriced += unpriced;
                    own.unpriced += unpriced;
                    summary.unpriced_tokens += unpriced;
                }
            }

            for slot in ledger
                .slots
                .iter()
                .filter(|slot| bounds.contain(slot.start))
            {
                let date = calendar.start_of_day(slot.start);
                let hour = calendar.start_of_hour(slot.start);
                for (id, split) in slot.models.iter().filter(|(id, _)| is_this(id)) {
                    let Some(tokens) = split
                        .checked_total()
                        .filter(|tokens| *tokens > 0 && timed.add(Some(*tokens)))
                    else {
                        continue;
                    };
                    *by_slot.entry((date, id)).or_insert(0) += tokens;
                    *hours.entry(calendar.hour(slot.start)).or_insert(0) += tokens;
                    let held = trend.hour_tally.entry(hour).or_default();
                    if let Some(sum) = held.checked_add(split) {
                        *held = sum;
                    }
                }
                for (_, timing) in slot.timings.iter().filter(|(id, _)| is_this(id)) {
                    time(&mut trend.day_timing, date, timing);
                    time(&mut trend.hour_timing, hour, timing);
                }
            }
            hours_complete &= by_day == by_slot;
        }

        if agents.is_empty() {
            return Self {
                name: summary.name,
                ..Self::default()
            };
        }

        summary.uses_custom_price = !summary.raw_ids.is_disjoint(custom);
        summary.tokens = modeled.total;
        if tally_complete && tally.accounts_for(summary.tokens, unclassified_total) {
            summary.tally = Some(tally);
            summary.unclassified_tokens = unclassified_total;
        }
        hours_complete &= !timed.is_partial && !counted.is_partial;
        summary.hours = hours_complete.then_some(hours);
        summary.has_partial_counts |= counted.is_partial || modeled.is_partial;
        summary.agents = agents
            .into_iter()
            .map(|(agent, sum)| ModelAgent {
                agent,
                tokens: sum.tokens,
                cost: sum.cost.map(TokenCost::total),
                unpriced_tokens: sum.unpriced,
            })
            .collect();
        summary.agents.sort_by(|a, b| {
            b.tokens
                .cmp(&a.tokens)
                .then_with(|| a.agent.name().cmp(b.agent.name()))
        });
        summary.days = bounds
            .days(days.keys().copied(), today, calendar)
            .into_iter()
            .map(|date| {
                // Nothing is missing on a quiet day: its kinds are all zero.
                let sum = days.remove(&date).unwrap_or_default();
                let known = !sum.tally_is_broken;
                ModelDay {
                    date,
                    tokens: sum.tokens,
                    tally: known.then_some(sum.tally),
                    cost: sum.cost,
                    unpriced_tokens: sum.unpriced,
                    unclassified_tokens: if known { sum.unclassified } else { 0 },
                }
            })
            .collect();
        summary.add_trend(&trend, hours_complete, now, calendar);
        summary
    }

    fn add_trend(
        &mut self,
        from: &Trend,
        hours_complete: bool,
        now: Instant,
        calendar: LedgerCalendar,
    ) {
        let fewest = FEWEST_TIMED_PER_POINT;
        let timed = self
            .days
            .iter()
            .filter_map(|day| from.day_timing.get(&day.date))
            .fold(ReplyTiming::default(), |sum, timing| sum.add(timing));
        self.average_speed = speed(Some(&timed), UsageLedger::FEWEST_TIMED_REPLIES);
        self.average_first_token = first_token(Some(&timed), UsageLedger::FEWEST_TIMED_REPLIES);
        let vouched = |day: &ModelDay| day.tokens > 0 && !from.cache_unvouched.contains(&day.date);
        if self.days.iter().all(|day| day.tokens <= 0 || vouched(day)) {
            self.cache_hit_rate = cache_hit_rate(self.tally.as_ref());
        }

        // A day or two is a line of hours, anything longer one of days.
        self.trend_is_hourly = self.days.len() <= 2;
        if !self.trend_is_hourly {
            self.trend = self
                .days
                .iter()
                .map(|day| TrendPoint {
                    start: day.date,
                    tokens: Some(day.tokens),
                    cache_hit_rate: cache_hit_rate(day.tally.as_ref()).filter(|_| vouched(day)),
                    tokens_per_second: speed(from.day_timing.get(&day.date), fewest),
                    first_token: first_token(from.day_timing.get(&day.date), fewest),
                })
                .collect();
            return;
        }
        let this_hour = calendar.start_of_hour(now);
        for day in &self.days {
            // The day's own hours: 23 or 25 when the clocks change.
            let end = calendar
                .add_one_day(day.date)
                .map_or(day.date + TimeDelta::hours(24), |at| {
                    calendar.start_of_day(at)
                });
            let mut hour = day.date;
            while hour < end && hour <= this_hour {
                let tally = from.hour_tally.get(&hour);
                let tokens = tally
                    .and_then(TokenTally::checked_total)
                    .unwrap_or_default();
                self.trend.push(TrendPoint {
                    start: hour,
                    tokens: hours_complete.then_some(tokens),
                    cache_hit_rate: cache_hit_rate(tally).filter(|_| tokens > 0 && vouched(day)),
                    tokens_per_second: speed(from.hour_timing.get(&hour), fewest),
                    first_token: first_token(from.hour_timing.get(&hour), fewest),
                });
                hour += TimeDelta::hours(1);
            }
        }
    }
}

#[cfg(test)]
#[path = "model_summary_tests.rs"]
mod tests;

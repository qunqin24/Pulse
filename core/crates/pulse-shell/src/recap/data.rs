//! What one day, week, month or year held: Swift's `Recap.swift`,
//! `RecapBuild.swift` and `RecapInsights.swift`. Figures only, no words.
//! What is missing is None, never zero.
use chrono::{Datelike, Days, Months, NaiveDate, TimeDelta};
use pulse_engine::{
    PriceTable, TokenTally,
    prices::ModelPriceLookup,
    recap_notice::RecapPeriod,
    usage_ledger::{CacheReading, LedgerCalendar, LedgerDay, UsageLedger},
};
use pulse_model::Instant;
use pulse_spend::{Bounds, Ledgers, SpendAgent, SpendSummary};
use std::collections::{BTreeMap, BTreeSet};

/// Work before this hour, after midnight, belongs to the night before.
pub const NIGHT_ENDS_AT: u32 = 5;
/// A stretch that begins at this hour or later and is still going when the
/// night ends is a morning's start.
const MORNING_BEGINS_AT: u32 = 3;
/// The quiet that ends a stretch of work, in minutes.
const WORK_BREAK: i64 = 3 * 60;
/// A longer stretch is a program left running, not a day of work.
const LONGEST_WORKDAY: i64 = 20 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Day,
    Week,
    Month,
    Year,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::Year];

    pub fn id(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
        }
    }
}

pub fn kind(period: RecapPeriod) -> Kind {
    match period {
        RecapPeriod::Day { .. } => Kind::Day,
        RecapPeriod::Week { .. } => Kind::Week,
        RecapPeriod::Month { .. } => Kind::Month,
        RecapPeriod::Year(_) => Kind::Year,
    }
}

/// The first day of the period and the day after its last. None for a date
/// that is not on the calendar. Days are counted and not hours, so the day the
/// clocks change is 23 or 25 hours and a week across it is still seven days.
pub fn bounds(period: RecapPeriod) -> Option<(NaiveDate, NaiveDate)> {
    let date = NaiveDate::from_ymd_opt;
    match period {
        RecapPeriod::Month { year, month } => {
            let start = date(year, month, 1)?;
            Some((start, start.checked_add_months(Months::new(1))?))
        }
        RecapPeriod::Year(year) => Some((date(year, 1, 1)?, date(year.checked_add(1)?, 1, 1)?)),
        RecapPeriod::Day { year, month, day } => {
            let start = date(year, month, day)?;
            Some((start, start.succ_opt()?))
        }
        RecapPeriod::Week { year, month, day } => {
            let start = date(year, month, day)?;
            Some((start, start.checked_add_days(Days::new(7))?))
        }
    }
}

/// The day or the week that begins on `date`.
pub fn day_of(date: NaiveDate) -> RecapPeriod {
    RecapPeriod::Day {
        year: date.year(),
        month: date.month(),
        day: date.day(),
    }
}

pub fn week_of(start: NaiveDate) -> RecapPeriod {
    RecapPeriod::Week {
        year: start.year(),
        month: start.month(),
        day: start.day(),
    }
}

pub fn previous(period: RecapPeriod) -> Option<RecapPeriod> {
    let (start, _) = bounds(period)?;
    match period {
        RecapPeriod::Year(year) => Some(RecapPeriod::Year(year.checked_sub(1)?)),
        RecapPeriod::Day { .. } => start.pred_opt().map(day_of),
        RecapPeriod::Week { .. } => start.checked_sub_days(Days::new(7)).map(week_of),
        RecapPeriod::Month { .. } => {
            let start = start.checked_sub_months(Months::new(1))?;
            Some(RecapPeriod::Month {
                year: start.year(),
                month: start.month(),
            })
        }
    }
}

pub fn days_in_month(date: NaiveDate) -> u32 {
    date.with_day(1)
        .and_then(|first| first.checked_add_months(Months::new(1)))
        .and_then(|next| next.pred_opt())
        .map_or(30, |last| last.day())
}

/// Monday = 0.
pub fn weekday_index(date: NaiveDate) -> usize {
    date.weekday().num_days_from_monday() as usize
}

/// A label from where in the day the work fell: each a plain majority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Persona {
    NightOwl,
    EarlyBird,
    DayShift,
    AllDay,
}

impl Persona {
    pub fn of(hours: &[i64]) -> Option<Self> {
        let total = TokenTally::checked_sum(hours).filter(|total| *total > 0)?;
        if hours.len() != 24 {
            return None;
        }
        let share = |from: usize, to: usize| {
            hours.iter().take(to).skip(from).sum::<i64>() as f64 / total as f64
        };
        Some(if share(21, 24) + share(0, 5) > 0.5 {
            Self::NightOwl
        } else if share(5, 10) > 0.5 {
            Self::EarlyBird
        } else if share(10, 18) > 0.5 {
            Self::DayShift
        } else {
            Self::AllDay
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    pub date: NaiveDate,
    pub tokens: i64,
    /// None when none of the day's work had a price.
    pub cost: Option<f64>,
}

/// One month of a year recap.
#[derive(Clone, Debug, PartialEq)]
pub struct Month {
    pub month: u32,
    pub tokens: i64,
    pub cost: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelShare {
    pub name: String,
    pub tokens: i64,
    pub share: f64,
    pub cost: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentShare {
    pub agent: SpendAgent,
    pub tokens: i64,
    pub share: f64,
    pub active_dates: BTreeSet<NaiveDate>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectShare {
    pub name: String,
    pub share: f64,
    pub sessions: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recap {
    pub period: RecapPeriod,
    pub start: NaiveDate,
    pub in_progress: bool,
    pub tokens: i64,
    pub cost: Option<f64>,
    pub unpriced_tokens: i64,
    pub previous_tokens: Option<i64>,
    /// The days `previous_tokens` was counted over.
    pub previous_days: Option<i64>,
    pub active_days: usize,
    pub elapsed_days: usize,
    pub sessions: usize,
    /// Every day of the period up to today, quiet ones too.
    pub days: Vec<Day>,
    /// Twelve for a year, else none.
    pub months: Vec<Month>,
    pub hours: Option<Vec<i64>>,
    pub peak_hour: Option<u32>,
    /// Minutes after the midnight of the day the latest stretch began.
    pub latest_minute: Option<i64>,
    pub late_nights: usize,
    pub persona: Option<Persona>,
    pub models: Vec<ModelShare>,
    pub agents: Vec<AgentShare>,
    pub projects: Vec<ProjectShare>,
    pub cache_hit_rate: Option<f64>,
    pub cache_savings: Option<f64>,
    pub current_streak: usize,
    pub longest_streak: usize,
    pub busiest_day: Option<Day>,
    pub partial: bool,
    /// The first day with a record, when that is inside the period after its
    /// first day. Before it nothing was seen, which is not a quiet day.
    pub records_begin: Option<NaiveDate>,
    pub untimed_tokens: i64,
    pub cache_unmeasured_tokens: i64,
}

/// The longest run of days with work, and the run that ends on the last day.
/// A quiet today does not end a running period's run until it has passed.
pub fn streaks(days: &[Day], in_progress: bool) -> (usize, usize) {
    let (mut longest, mut run) = (0, 0);
    for day in days {
        run = if day.tokens > 0 { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let mut rest = days.iter().rev().peekable();
    if in_progress {
        rest.next_if(|day| day.tokens == 0);
    }
    (rest.take_while(|day| day.tokens > 0).count(), longest)
}

/// The earliest day any record of this computer is for, not before 2020.
pub fn earliest(ledgers: &Ledgers, calendar: LedgerCalendar) -> Option<NaiveDate> {
    let found = ledgers
        .values()
        .filter(|ledger| ledger.origin.supports_token_spend())
        .filter_map(|ledger| ledger.earliest.or(ledger.days.first().map(|day| day.date)))
        .min()?;
    let date = calendar.local(found).date();
    Some(NaiveDate::from_ymd_opt(2020, 1, 1).map_or(date, |floor| date.max(floor)))
}

fn money(cost: f64, tokens: i64, unpriced: i64) -> Option<f64> {
    (tokens > 0)
        .then(|| UsageLedger::shown_cost(cost, tokens, unpriced))
        .flatten()
}

fn summed(
    ledgers: &Ledgers,
    from: NaiveDate,
    until: NaiveDate,
    now: Instant,
    calendar: LedgerCalendar,
) -> SpendSummary {
    let bounds = Bounds {
        from: calendar.day(from),
        until: calendar.day(until),
    };
    SpendSummary::of(ledgers, bounds, now, calendar, &BTreeSet::new())
}

/// The tokens of a period, for the rule of the monthly notification.
pub fn tokens_of(
    ledgers: &Ledgers,
    period: RecapPeriod,
    now: Instant,
    calendar: LedgerCalendar,
) -> Option<i64> {
    let (start, end) = bounds(period)?;
    Some(summed(ledgers, start, end, now, calendar).tokens)
}

/// The same work with no cache: reads and writes billed as fresh input.
fn without_cache(tally: &TokenTally) -> TokenTally {
    let mut copy = tally.clone();
    copy.input = copy
        .input
        .saturating_add(copy.cache_read)
        .saturating_add(copy.cache_write);
    (copy.cache_read, copy.cache_write, copy.cache_write1h) = (0, 0, 0);
    copy.context_bands = tally
        .context_bands
        .iter()
        .map(|(band, held)| (*band, without_cache(held)))
        .collect();
    copy
}

/// A stretch of work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stretch {
    pub first: Instant,
    pub last: Instant,
    /// Where it ended, in minutes after the midnight of the day it belongs to.
    pub end_minute: i64,
    /// Whether it ran past that midnight.
    pub late: bool,
}

/// When this ledger has work inside the period: each quarter-hour's start and
/// each session's last record. None from a store without a time of day.
pub fn instants(ledger: &UsageLedger, inside: impl Fn(Instant) -> bool) -> Vec<Instant> {
    if ledger.has_aggregate_timing {
        return Vec::new();
    }
    let slots = ledger.slots.iter().filter(|slot| slot.tokens > 0);
    let sessions = ledger.sessions.iter().filter(|one| !one.slots.is_empty());
    slots
        .map(|slot| slot.start)
        .chain(sessions.map(|session| session.end))
        .filter(|at| inside(*at))
        .collect()
}

/// One that begins before 05:00 belongs to the evening before, unless it is a
/// morning's start: from 03:00 and on past 05:00, or on past noon.
pub fn stretches(mut instants: Vec<Instant>, calendar: LedgerCalendar) -> Vec<Stretch> {
    instants.sort();
    let mut result = Vec::new();
    let mut held: Option<(Instant, Instant)> = None;
    let mut close = |(first, last): (Instant, Instant)| {
        if last - first > TimeDelta::minutes(LONGEST_WORKDAY) {
            return;
        }
        let start = calendar.hour(first);
        let today = calendar.local(first).date();
        let passed = |hour| {
            today
                .and_hms_opt(hour, 0, 0)
                .is_some_and(|at| calendar.local(last) >= at)
        };
        let night = start < NIGHT_ENDS_AT
            && !(start >= MORNING_BEGINS_AT && passed(NIGHT_ENDS_AT))
            && !passed(12);
        let today = calendar.start_of_day(first);
        let midnight = if night {
            calendar.add_days(today, -1).unwrap_or(today)
        } else {
            today
        };
        let next = calendar.add_days(midnight, 1).unwrap_or(midnight);
        result.push(Stretch {
            first,
            last,
            end_minute: (last - midnight).num_minutes(),
            late: last >= next,
        });
    };
    for instant in instants {
        held = Some(match held {
            Some((first, last)) if instant - last <= TimeDelta::minutes(WORK_BREAK) => {
                (first, instant)
            }
            Some(stretch) => {
                close(stretch);
                (instant, instant)
            }
            None => (instant, instant),
        });
    }
    if let Some(stretch) = held {
        close(stretch);
    }
    result
}

impl Recap {
    /// A period that has not begun is an empty recap. None only for a date
    /// that is not on the calendar.
    #[allow(clippy::too_many_lines)]
    pub fn build(
        period: RecapPeriod,
        ledgers: &Ledgers,
        prices: &PriceTable,
        now: Instant,
        calendar: LedgerCalendar,
    ) -> Option<Self> {
        let (start, last_end) = bounds(period)?;
        let today = calendar.local(now).date();
        let tomorrow = today.succ_opt().unwrap_or(today);
        let in_progress = today >= start && today < last_end;
        let end = last_end.min(start.max(tomorrow));
        let inside = |date: NaiveDate| date >= start && date < end;
        let date_of = |at: Instant| calendar.local(at).date();

        let summary = summed(ledgers, start, end, now, calendar);
        let elapsed_days = summary.days.len();
        let first_record = earliest(ledgers, calendar);
        let records_begin = first_record.filter(|first| *first > start && *first < end);

        // A running period against as many days of the one before; a finished
        // one against all of it. Nothing from before the first record.
        let (mut previous_tokens, mut previous_days) = (None, None);
        if let Some((before_start, before_end)) = previous(period).and_then(bounds) {
            let same = before_start
                .checked_add_days(Days::new(elapsed_days as u64))
                .unwrap_or(before_end);
            let until = if in_progress {
                before_end.min(same)
            } else {
                before_end
            };
            let from = first_record.map_or(before_start, |first| first.max(before_start));
            if elapsed_days > 0 && from < until {
                let tokens = summed(ledgers, from, until, now, calendar).tokens;
                if tokens > 0 {
                    previous_tokens = Some(tokens);
                    previous_days = Some((until - from).num_days());
                }
            }
        }

        let days: Vec<Day> = summary
            .days
            .iter()
            .map(|day| Day {
                date: date_of(day.date),
                tokens: day.tokens,
                cost: money(day.cost, day.tokens, day.unpriced_tokens),
            })
            .collect();

        let months = if matches!(period, RecapPeriod::Year(_)) {
            (1..=12)
                .map(|month| {
                    let (mut tokens, mut cost, mut unpriced) = (0, 0., 0);
                    for day in &summary.days {
                        if date_of(day.date).month() == month {
                            tokens += day.tokens;
                            cost += day.cost;
                            unpriced += day.unpriced_tokens;
                        }
                    }
                    Month {
                        month,
                        tokens,
                        cost: money(cost, tokens, unpriced),
                    }
                })
                .collect()
        } else {
            Vec::new()
        };

        // The earliest of the heaviest days.
        let mut busiest_day: Option<&Day> = None;
        for day in &days {
            if day.tokens > busiest_day.map_or(0, |held| held.tokens) {
                busiest_day = Some(day);
            }
        }
        let busiest_day = busiest_day.cloned();

        // A tool without a time of day would put its work at invented hours,
        // so only it is left out of the hours.
        let mut untimed_tokens = 0;
        let mut hour_map = summary.hours.clone();
        if summary.has_aggregate_timing {
            let timed: Ledgers = ledgers
                .iter()
                .filter(|(_, ledger)| !ledger.has_aggregate_timing)
                .map(|(agent, ledger)| (*agent, ledger.clone()))
                .collect();
            let timed = summed(&timed, start, end, now, calendar);
            untimed_tokens = (summary.tokens - timed.tokens).max(0);
            hour_map = timed.hours;
        }
        let hours: Option<Vec<i64>> = (hour_map.values().any(|tokens| *tokens > 0)).then(|| {
            (0..24)
                .map(|hour| hour_map.get(&hour).copied().unwrap_or(0))
                .collect()
        });
        let peak_hour = hours.as_ref().and_then(|hours| {
            // The earliest of equals.
            let top = hours.iter().copied().max()?;
            hours
                .iter()
                .position(|tokens| *tokens == top)
                .map(|at| at as u32)
        });

        let mut lookup = ModelPriceLookup::new(prices);
        let mut worked = Vec::new();
        let mut cache_tally = TokenTally::default();
        let mut cache_unmeasured = 0;
        let mut savings = 0.;
        let mut has_priced_reads = false;
        let mut model_money: BTreeMap<String, f64> = BTreeMap::new();
        for own in &summary.agents {
            let Some(ledger) = ledgers.get(&own.agent) else {
                continue;
            };
            worked.extend(instants(ledger, |at| inside(date_of(at))));
            let span: Vec<LedgerDay> = ledger
                .days
                .iter()
                .filter(|day| inside(date_of(day.date)))
                .cloned()
                .collect();
            if own.agent.reports_cache_reads() {
                match ledger.cache_reading(&span) {
                    CacheReading::Measured(tally) => cache_tally = cache_tally + tally,
                    CacheReading::Unrecorded => {}
                    CacheReading::Unvouched => cache_unmeasured += own.tokens,
                }
            }
            for day in &span {
                for (raw, costs) in &day.model_costs {
                    let name = ledger.model_names.get(raw).unwrap_or(raw);
                    *model_money.entry(name.clone()).or_default() += costs.total();
                }
                if !own.agent.reports_cache_reads() {
                    continue;
                }
                for (raw, tally) in &day.model_tallies {
                    if (tally.cache_read <= 0 && tally.cache_write <= 0)
                        || tally.checked_total().is_none()
                    {
                        continue;
                    }
                    let Some(price) = lookup.price(raw, own.agent.price_vendor()) else {
                        continue;
                    };
                    savings += without_cache(tally).cost(&price) - tally.cost(&price);
                    has_priced_reads |= tally.cache_read > 0;
                }
            }
        }
        let cache_input = cache_tally
            .input
            .saturating_add(cache_tally.cache_write)
            .saturating_add(cache_tally.cache_read);
        let cache_hit_rate =
            (cache_input != 0).then_some(cache_tally.cache_read as f64 / cache_input as f64);

        let tokens = summary.tokens;
        let share = |part: i64| {
            if tokens > 0 {
                (part as f64 / tokens as f64).min(1.)
            } else {
                0.
            }
        };
        let agents = summary
            .agents
            .iter()
            .map(|row| {
                let own: Ledgers = ledgers
                    .iter()
                    .filter(|(agent, _)| **agent == row.agent)
                    .map(|(agent, ledger)| (*agent, ledger.clone()))
                    .collect();
                let active_dates = summed(&own, start, end, now, calendar)
                    .days
                    .iter()
                    .filter(|day| day.tokens > 0)
                    .map(|day| date_of(day.date))
                    .collect();
                AgentShare {
                    agent: row.agent,
                    tokens: row.tokens,
                    share: share(row.tokens),
                    active_dates,
                }
            })
            .collect();

        let stretches = stretches(worked, calendar);
        let (current_streak, longest_streak) = streaks(&days, in_progress);

        Some(Self {
            period,
            start,
            in_progress,
            tokens,
            cost: money(summary.cost, tokens, summary.unpriced_tokens),
            unpriced_tokens: summary.unpriced_tokens,
            previous_tokens,
            previous_days,
            active_days: summary.active_days(),
            elapsed_days,
            sessions: summary.sessions.len(),
            days,
            months,
            persona: hours.as_deref().and_then(Persona::of),
            hours,
            peak_hour,
            latest_minute: stretches.iter().map(|one| one.end_minute).max(),
            late_nights: stretches.iter().filter(|one| one.late).count(),
            models: summary
                .models
                .iter()
                .map(|model| ModelShare {
                    name: model.name.clone(),
                    tokens: model.tokens,
                    share: share(model.tokens),
                    cost: model_money.get(&model.name).copied(),
                })
                .collect(),
            agents,
            projects: summary
                .projects
                .iter()
                .filter(|project| project.tokens > 0)
                .map(|project| ProjectShare {
                    name: project.name.clone(),
                    share: share(project.tokens),
                    sessions: project.sessions,
                })
                .collect(),
            cache_hit_rate,
            cache_savings: has_priced_reads.then_some(savings),
            current_streak,
            longest_streak,
            busiest_day,
            partial: summary.has_partial_counts,
            records_begin,
            untimed_tokens,
            cache_unmeasured_tokens: if cache_hit_rate.is_some() {
                cache_unmeasured
            } else {
                0
            },
        })
    }
}

// ---- What the cards read off a recap beyond its own fields

/// The days of the week against the weekend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Split {
    pub tokens: i64,
    pub days: usize,
    pub active: usize,
}

/// A week of the period, Monday to Sunday, clipped to the period.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Week {
    pub first: NaiveDate,
    pub last: NaiveDate,
    pub tokens: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub first: NaiveDate,
    pub last: NaiveDate,
    pub length: usize,
}

/// The longest streak as a chain of at most nine days around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chain {
    /// Whether each day drawn is of the run.
    pub days: Vec<bool>,
    pub first: NaiveDate,
    pub last: NaiveDate,
}

pub const CHAIN_WIDTH: usize = 9;

/// What one agent's strip shows for a day or a month.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Used,
    Other,
    QuietWeekend,
    Quiet,
    /// Not seen: still to come, or before the first record.
    ToCome,
}

/// Where the first of the heaviest values is; None when all are nothing.
pub fn first_top(values: impl IntoIterator<Item = i64>) -> Option<usize> {
    let mut best = None;
    let mut top = 0;
    for (index, value) in values.into_iter().enumerate() {
        if value > top {
            (best, top) = (Some(index), value);
        }
    }
    best
}

impl Recap {
    pub fn is_empty(&self) -> bool {
        self.tokens == 0
    }

    pub fn is_before_records(&self, date: NaiveDate) -> bool {
        self.records_begin.is_some_and(|begin| date < begin)
    }

    /// The days that could have been seen.
    pub fn observed(&self) -> impl Iterator<Item = &Day> {
        self.days
            .iter()
            .filter(|day| !self.is_before_records(day.date))
    }

    pub fn observed_days(&self) -> usize {
        match self.records_begin {
            Some(_) => self.observed().count(),
            None => self.elapsed_days,
        }
    }

    /// Tokens on an average day of each weekday, Monday first. None for one
    /// the period has not had.
    pub fn weekday_averages(&self) -> [Option<i64>; 7] {
        let mut sums = [(0_i64, 0_i64); 7];
        for day in self.observed() {
            if let Some((tokens, count)) = sums.get_mut(weekday_index(day.date)) {
                *tokens = tokens.saturating_add(day.tokens);
                *count += 1;
            }
        }
        sums.map(|(tokens, count)| (count > 0).then(|| tokens / count))
    }

    /// Weekdays and the weekend. None where there are no tokens to split.
    pub fn work_split(&self) -> Option<(Split, Split)> {
        self.days.iter().any(|day| day.tokens > 0).then(|| {
            let mut both = (Split::default(), Split::default());
            for day in self.observed() {
                let side = if weekday_index(day.date) >= 5 {
                    &mut both.1
                } else {
                    &mut both.0
                };
                side.tokens = side.tokens.saturating_add(day.tokens);
                side.days += 1;
                side.active += usize::from(day.tokens > 0);
            }
            both
        })
    }

    pub fn weeks(&self) -> Vec<Week> {
        let mut weeks: Vec<Week> = Vec::new();
        for day in self.observed() {
            match weeks.last_mut() {
                Some(week) if day.date.iso_week() == week.first.iso_week() => {
                    week.last = day.date;
                    week.tokens = week.tokens.saturating_add(day.tokens);
                }
                _ => weeks.push(Week {
                    first: day.date,
                    last: day.date,
                    tokens: day.tokens,
                }),
            }
        }
        weeks
    }

    pub fn longest_run(&self) -> Option<Run> {
        let mut best: Option<Run> = None;
        let mut start = None;
        let mut length = 0;
        for day in self.observed() {
            if day.tokens > 0 {
                let first = *start.get_or_insert(day.date);
                length += 1;
                if length > best.map_or(0, |run| run.length) {
                    best = Some(Run {
                        first,
                        last: day.date,
                        length,
                    });
                }
            } else {
                (start, length) = (None, 0);
            }
        }
        best
    }

    pub fn streak_chain(&self) -> Option<Chain> {
        let observed: Vec<NaiveDate> = self.observed().map(|day| day.date).collect();
        let run = self.longest_run()?;
        let from = observed.iter().position(|date| *date == run.first)?;
        if run.length >= CHAIN_WIDTH {
            return Some(Chain {
                days: vec![true; CHAIN_WIDTH],
                first: run.first,
                last: run.last,
            });
        }
        let window = CHAIN_WIDTH.min(observed.len());
        // The run in the middle where it can be, else against the edge.
        let start = from
            .saturating_sub((window - run.length) / 2)
            .min(observed.len() - window);
        let shown = observed.get(start..start + window)?;
        Some(Chain {
            days: (start..start + window)
                .map(|at| (from..from + run.length).contains(&at))
                .collect(),
            first: *shown.first()?,
            last: *shown.last()?,
        })
    }

    /// The earliest hour from five in the morning with any work.
    pub fn first_hour(&self) -> Option<u32> {
        let hours = self.hours.as_ref()?;
        (NIGHT_ENDS_AT..24).find(|hour| hours.get(*hour as usize).is_some_and(|n| *n > 0))
    }

    /// The four quarters of the day, midnight first: tokens and share.
    pub fn quarters(&self) -> Option<Vec<(i64, f64)>> {
        let hours = self.hours.as_ref()?;
        let total: i64 = hours.iter().sum();
        (total > 0).then(|| {
            hours
                .chunks(6)
                .map(|chunk| {
                    let tokens: i64 = chunk.iter().sum();
                    (tokens, tokens as f64 / total as f64)
                })
                .collect()
        })
    }

    /// The four hours in a row, past midnight too, that held the most: where
    /// they start and their share.
    pub fn busiest_hours(&self) -> Option<(u32, f64)> {
        let hours = self.hours.as_ref().filter(|hours| hours.len() == 24)?;
        let total: i64 = hours.iter().sum();
        let sum = |start: usize| {
            (0..4)
                .filter_map(|step| hours.get((start + step) % 24))
                .sum::<i64>()
        };
        let best = first_top((0..24).map(sum))?;
        (total > 0).then(|| (best as u32, sum(best) as f64 / total as f64))
    }

    /// Money for a million tokens, over those that had a price.
    pub fn cost_per_million(&self) -> Option<f64> {
        let priced = self.tokens - self.unpriced_tokens;
        self.cost
            .filter(|_| priced > 0)
            .map(|cost| cost / priced as f64 * 1_000_000.)
    }

    pub fn cost_per_active_day(&self) -> Option<f64> {
        self.cost
            .filter(|_| self.active_days > 0)
            .map(|cost| cost / self.active_days as f64)
    }

    /// The earliest of the dearest days among those with a price.
    pub fn costliest_day(&self) -> Option<&Day> {
        let mut best: Option<&Day> = None;
        for day in self.observed() {
            if day.cost.unwrap_or(0.) > best.and_then(|held| held.cost).unwrap_or(0.) {
                best = Some(day);
            }
        }
        best
    }

    /// The first day of month `index` of the year recap.
    pub fn month_start(&self, index: usize) -> Option<NaiveDate> {
        self.start.checked_add_months(Months::new(index as u32))
    }

    pub fn is_month_to_come(&self, index: usize) -> bool {
        self.in_progress
            && matches!(self.period, RecapPeriod::Year(_))
            && self
                .days
                .last()
                .zip(self.month_start(index))
                .is_some_and(|(last, start)| start > last.date)
    }

    /// Still to come, or wholly before the first record.
    pub fn is_month_unrecorded(&self, index: usize) -> bool {
        let before = matches!(self.period, RecapPeriod::Year(_))
            && self
                .records_begin
                .zip(self.month_start(index + 1))
                .is_some_and(|(begin, next)| next <= begin);
        before || self.is_month_to_come(index)
    }

    /// Money by day, or by month for a year: a quiet one a real zero, None for
    /// one with no figure. Nothing when nothing had a price.
    pub fn cost_bars(&self) -> Option<Vec<Option<f64>>> {
        let bars: Vec<Option<f64>> = match kind(self.period) {
            // One day is one bar.
            Kind::Day => return None,
            Kind::Week | Kind::Month => self
                .days
                .iter()
                .map(|day| match () {
                    () if self.is_before_records(day.date) => None,
                    () if day.tokens > 0 => day.cost,
                    () => Some(0.),
                })
                .collect(),
            Kind::Year => self
                .months
                .iter()
                .enumerate()
                .map(|(index, month)| match () {
                    () if self.is_month_unrecorded(index) => None,
                    () if month.tokens > 0 => month.cost,
                    () => Some(0.),
                })
                .collect(),
        };
        bars.iter()
            .any(|bar| bar.unwrap_or(0.) > 0.)
            .then_some(bars)
    }

    fn day_marks(&self, agent: &AgentShare) -> Vec<Mark> {
        self.days
            .iter()
            .map(|day| {
                if self.is_before_records(day.date) {
                    Mark::ToCome
                } else if agent.active_dates.contains(&day.date) {
                    Mark::Used
                } else if day.tokens > 0 {
                    Mark::Other
                } else if weekday_index(day.date) >= 5 {
                    Mark::QuietWeekend
                } else {
                    Mark::Quiet
                }
            })
            .collect()
    }

    /// Days for a week or a month, months for a year, and none for a day,
    /// where one cell says nothing the row does not. A running week's days to
    /// come are marked too, so that it reads as a week.
    pub fn marks(&self, agent: &AgentShare) -> Vec<Mark> {
        match kind(self.period) {
            Kind::Day => Vec::new(),
            Kind::Week => {
                let mut marks = self.day_marks(agent);
                marks.resize(marks.len().max(7), Mark::ToCome);
                marks
            }
            Kind::Month => self.day_marks(agent),
            Kind::Year => self
                .months
                .iter()
                .enumerate()
                .map(|(index, month)| {
                    if self.is_month_unrecorded(index) {
                        Mark::ToCome
                    } else if agent
                        .active_dates
                        .iter()
                        .any(|date| date.month() == month.month)
                    {
                        Mark::Used
                    } else if month.tokens > 0 {
                        Mark::Other
                    } else {
                        Mark::Quiet
                    }
                })
                .collect(),
        }
    }
}

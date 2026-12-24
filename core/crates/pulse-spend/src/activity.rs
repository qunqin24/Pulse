//! The last twelve months in columns of weeks: Swift's `TokenActivity.swift`.
use crate::Ledgers;
use chrono::{Datelike, Months, NaiveDate, TimeDelta, Weekday};
use pulse_engine::{
    Instant,
    usage_ledger::{LedgerCalendar, TokenCountSum, adding_tokens},
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityDay {
    /// Outside the twelve months, or still to come.
    Outside,
    /// Before the first record: nobody knows, which is not a quiet day.
    Unrecorded,
    Tokens(i64),
}

impl ActivityDay {
    pub fn tokens(self) -> Option<i64> {
        match self {
            Self::Tokens(tokens) => Some(tokens),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityWeek {
    pub start: NaiveDate,
    pub days: [ActivityDay; 7],
}

impl ActivityWeek {
    /// The days with a count, quiet ones included.
    pub fn drawn(&self) -> impl Iterator<Item = (NaiveDate, i64)> + '_ {
        self.days
            .iter()
            .zip(0i64..)
            .filter_map(|(day, row)| Some((self.start + TimeDelta::days(row), day.tokens()?)))
    }

    pub fn has_data(&self) -> bool {
        self.drawn().next().is_some()
    }

    pub fn tokens(&self) -> i64 {
        self.drawn()
            .fold(0, |sum, (_, tokens)| adding_tokens(sum, tokens))
    }

    /// The first and the last day drawn.
    pub fn range(&self) -> Option<(NaiveDate, NaiveDate)> {
        Some((self.drawn().next()?.0, self.drawn().last()?.0))
    }
}

/// The total up to and including one day, and where it is among the columns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActivityPoint {
    pub date: NaiveDate,
    pub running: i64,
    pub position: f64,
}

/// Where a month's name goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonthMark {
    pub column: usize,
    pub date: NaiveDate,
    pub position: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TokenActivity {
    pub weeks: Vec<ActivityWeek>,
    pub total: i64,
    pub active_days: usize,
    /// The quartiles of the days with work.
    pub cuts: Vec<i64>,
    pub has_partial_counts: bool,
}

fn week_start(date: NaiveDate, first: Weekday) -> NaiveDate {
    date - TimeDelta::days(i64::from(date.weekday().days_since(first)))
}

/// The first day of the twelve months, and of the column it is in. Never more
/// than 53 columns.
pub fn window(today: NaiveDate, first: Weekday) -> (NaiveDate, NaiveDate) {
    let year = today.checked_sub_months(Months::new(12)).unwrap_or(today);
    let longest = week_start(today, first) - TimeDelta::weeks(52);
    let start = (year + TimeDelta::days(1)).max(longest);
    (start, week_start(start, first))
}

impl TokenActivity {
    pub fn of(
        ledgers: &Ledgers,
        now: Instant,
        calendar: LedgerCalendar,
        first_weekday: Weekday,
    ) -> Self {
        let today = calendar.local(now).date();
        let (start, grid_start) = window(today, first_weekday);
        let mut by_day: BTreeMap<NaiveDate, i64> = BTreeMap::new();
        let mut counted = TokenCountSum::default();
        let mut partial = false;
        let mut first: Option<NaiveDate> = None;
        for ledger in ledgers.values() {
            if !ledger.origin.supports_token_spend() {
                continue;
            }
            let mut contributes = false;
            for day in ledger.days.iter().filter(|day| day.tokens > 0) {
                let date = calendar.local(day.date).date();
                first = Some(first.map_or(date, |first| first.min(date)));
                if date < start || date > today || !counted.add(Some(day.tokens)) {
                    continue;
                }
                *by_day.entry(date).or_insert(0) += day.tokens;
                contributes = true;
            }
            partial |= contributes && ledger.has_partial_counts;
        }
        let Some(first) = first.filter(|first| *first <= today) else {
            return Self::default();
        };
        let first_drawn = first.max(start);

        let mut activity = Self::default();
        let mut cursor = grid_start;
        while cursor <= today {
            let mut days = [ActivityDay::Outside; 7];
            for (day, row) in days.iter_mut().zip(0i64..) {
                let date = cursor + TimeDelta::days(row);
                if date >= first_drawn && date <= today {
                    *day = ActivityDay::Tokens(by_day.get(&date).copied().unwrap_or_default());
                } else if date >= start && date < first_drawn {
                    *day = ActivityDay::Unrecorded;
                }
            }
            activity.weeks.push(ActivityWeek {
                start: cursor,
                days,
            });
            cursor += TimeDelta::weeks(1);
        }

        let mut busy: Vec<i64> = by_day.into_values().filter(|tokens| *tokens > 0).collect();
        busy.sort_unstable();
        activity.total = counted.total;
        activity.active_days = busy.len();
        activity.cuts = (1..=3)
            .filter_map(|quarter| {
                let at = ((busy.len() * quarter).div_ceil(4)).saturating_sub(1);
                busy.get(at.min(busy.len().saturating_sub(1))).copied()
            })
            .collect();
        activity.has_partial_counts = partial || counted.is_partial;
        activity
    }

    pub fn is_empty(&self) -> bool {
        self.weeks.is_empty()
    }

    /// How dark a day is, 1 to 4. A quiet day is 0.
    pub fn step(&self, tokens: i64) -> usize {
        if tokens <= 0 {
            return 0;
        }
        1 + self.cuts.iter().filter(|cut| tokens > **cut).count()
    }

    pub fn points(&self) -> Vec<ActivityPoint> {
        let mut running = 0;
        let mut points = Vec::new();
        for (column, week) in self.weeks.iter().enumerate() {
            for (date, tokens) in week.drawn() {
                running = adding_tokens(running, tokens);
                let row = (date - week.start).num_days() as f64;
                points.push(ActivityPoint {
                    date,
                    running,
                    position: column as f64 + (row + 0.5) / 7.,
                });
            }
        }
        points
    }

    /// Each month at its first day. One too close to the next gives way.
    pub fn month_marks(&self) -> Vec<MonthMark> {
        const NEAREST: f64 = 3.;
        let mut kept: Vec<MonthMark> = Vec::new();
        let mut previous = None;
        for (column, week) in self.weeks.iter().enumerate() {
            for (day, row) in week.days.iter().zip(0i64..) {
                if *day == ActivityDay::Outside {
                    continue;
                }
                let date = week.start + TimeDelta::days(row);
                if previous != Some(date.month()) {
                    let position = column as f64 + row as f64 / 7.;
                    if kept
                        .last()
                        .is_some_and(|last| position - last.position < NEAREST)
                    {
                        kept.pop();
                    }
                    kept.push(MonthMark {
                        column,
                        date,
                        position,
                    });
                }
                previous = Some(date.month());
            }
        }
        kept
    }
}

#[cfg(test)]
#[path = "activity_tests.rs"]
mod tests;

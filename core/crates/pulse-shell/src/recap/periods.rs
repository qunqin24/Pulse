//! Which periods the window offers and which one it opens on: Swift's
//! `RecapPeriods.swift`.
use super::data::{self, Kind, NIGHT_ENDS_AT};
use chrono::{Datelike, Days, NaiveDate, NaiveDateTime, Timelike, Weekday};
use pulse_engine::recap_notice::RecapPeriod;

/// The first days of a month (or year) in which the one just finished is what
/// is meant.
const EARLY_DAYS: u32 = 7;

/// `year * 12 + month0`, to count and compare months.
fn month_index(date: NaiveDate) -> i32 {
    date.year() * 12 + date.month0() as i32
}

fn month_at(index: i32) -> RecapPeriod {
    RecapPeriod::Month {
        year: index.div_euclid(12),
        month: index.rem_euclid(12) as u32 + 1,
    }
}

fn days_before(date: NaiveDate, days: u64) -> NaiveDate {
    date.checked_sub_days(Days::new(days)).unwrap_or(date)
}

/// The day the week holding `date` begins on, weeks starting on the reader's
/// own first weekday.
pub fn week_start(date: NaiveDate, first: Weekday) -> NaiveDate {
    days_before(date, u64::from(date.weekday().days_since(first)))
}

/// Dates from `last` back to `first`, `step` days apart, newest first.
fn stepped(last: NaiveDate, first: NaiveDate, step: u64) -> impl Iterator<Item = NaiveDate> {
    std::iter::successors(Some(last), move |date| {
        date.checked_sub_days(Days::new(step))
    })
    .take_while(move |date| *date >= first)
}

/// From the earliest record to now, newest first.
pub fn offered(
    kind: Kind,
    earliest: Option<NaiveDate>,
    today: NaiveDate,
    first_weekday: Weekday,
) -> Vec<RecapPeriod> {
    let from = earliest.map_or(today, |earliest| earliest.min(today));
    match kind {
        Kind::Day => stepped(today, from, 1).map(data::day_of).collect(),
        Kind::Week => stepped(
            week_start(today, first_weekday),
            week_start(from, first_weekday),
            7,
        )
        .map(data::week_of)
        .collect(),
        Kind::Month => (month_index(from)..=month_index(today))
            .rev()
            .map(month_at)
            .collect(),
        Kind::Year => (from.year()..=today.year())
            .rev()
            .map(RecapPeriod::Year)
            .collect(),
    }
}

/// The period of a kind the window opens on.
pub fn default_period(
    kind: Kind,
    earliest: Option<NaiveDate>,
    now: NaiveDateTime,
    first_weekday: Weekday,
) -> RecapPeriod {
    let today = now.date();
    let earliest = earliest.map(|earliest| earliest.min(today));
    match kind {
        // Yesterday until the night ends.
        Kind::Day => {
            let wanted = days_before(today, u64::from(now.hour() < NIGHT_ENDS_AT));
            data::day_of(earliest.map_or(wanted, |e| wanted.max(e)))
        }
        // Last week on a week's first day.
        Kind::Week => {
            let current = week_start(today, first_weekday);
            let wanted = days_before(current, if today == current { 7 } else { 0 });
            data::week_of(earliest.map_or(wanted, |e| wanted.max(week_start(e, first_weekday))))
        }
        Kind::Month => {
            let wanted = month_index(today) - i32::from(today.day() <= EARLY_DAYS);
            month_at(earliest.map_or(wanted, |e| wanted.max(month_index(e))))
        }
        Kind::Year => {
            let early = today.month() == 1 && today.day() <= EARLY_DAYS;
            let wanted = today.year() - i32::from(early);
            RecapPeriod::Year(earliest.map_or(wanted, |e| wanted.max(e.year())))
        }
    }
}

/// The period of another kind holding this one's last day, or today while it
/// runs.
pub fn switched(
    period: RecapPeriod,
    kind: Kind,
    earliest: Option<NaiveDate>,
    now: NaiveDateTime,
    first_weekday: Weekday,
) -> RecapPeriod {
    if data::kind(period) == kind {
        return period;
    }
    let Some((start, end)) = data::bounds(period) else {
        return default_period(kind, earliest, now, first_weekday);
    };
    let day = start.max(end.pred_opt().unwrap_or(start).min(now.date()));
    match kind {
        Kind::Day => data::day_of(day),
        Kind::Week => data::week_of(week_start(day, first_weekday)),
        Kind::Month => RecapPeriod::Month {
            year: day.year(),
            month: day.month(),
        },
        Kind::Year => RecapPeriod::Year(day.year()),
    }
}

/// The periods offered, with one asked for that is not among them where its
/// date falls.
pub fn listed(
    period: RecapPeriod,
    earliest: Option<NaiveDate>,
    today: NaiveDate,
    first_weekday: Weekday,
) -> Vec<RecapPeriod> {
    let mut list = offered(data::kind(period), earliest, today, first_weekday);
    if !list.contains(&period) {
        let start = |period: &RecapPeriod| data::bounds(*period).map(|(start, _)| start);
        let at = list
            .iter()
            .position(|known| start(known) < start(&period))
            .unwrap_or(list.len());
        list.insert(at, period);
    }
    list
}

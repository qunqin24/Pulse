//! Which periods the window offers and which one it opens on: Swift's
//! `RecapPeriods.swift`, months and years.
use super::data::{self, Kind};
use chrono::{Datelike, NaiveDate};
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

/// From the earliest record to now, newest first.
pub fn offered(kind: Kind, earliest: Option<NaiveDate>, today: NaiveDate) -> Vec<RecapPeriod> {
    let from = earliest.map_or(today, |earliest| earliest.min(today));
    match kind {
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
pub fn default_period(kind: Kind, earliest: Option<NaiveDate>, today: NaiveDate) -> RecapPeriod {
    let earliest = earliest.map(|earliest| earliest.min(today));
    match kind {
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
    today: NaiveDate,
) -> RecapPeriod {
    if data::kind(period) == kind {
        return period;
    }
    let Some((start, end)) = data::bounds(period) else {
        return default_period(kind, earliest, today);
    };
    let day = start.max(end.pred_opt().unwrap_or(start).min(today));
    match kind {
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
) -> Vec<RecapPeriod> {
    let mut list = offered(data::kind(period), earliest, today);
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

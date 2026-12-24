//! Swift's `TokenActivityTests` and the token sums of `ActivityOverflowTests`.
use super::*;
use crate::{
    SpendAgent,
    test_support::{UTC, ledgers},
};
use pulse_engine::usage_ledger::{LedgerDay, LedgerOrigin, UsageLedger};

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

/// Monday 5 October 2026, in the afternoon.
fn now() -> Instant {
    UTC.day(date(2026, 10, 5)).unwrap() + TimeDelta::hours(15)
}

fn ledger(days: &[(NaiveDate, i64)], calendar: LedgerCalendar) -> UsageLedger {
    UsageLedger {
        days: days
            .iter()
            .map(|(date, tokens)| {
                LedgerDay::new(
                    calendar.day(*date).unwrap(),
                    *tokens,
                    0.,
                    0,
                    BTreeMap::new(),
                )
            })
            .collect(),
        ..UsageLedger::empty()
    }
}

fn starting(days: &[(NaiveDate, i64)], first: Weekday) -> TokenActivity {
    let held = ledgers([(SpendAgent::ClaudeCode, ledger(days, UTC))]);
    TokenActivity::of(&held, now(), UTC, first)
}

fn activity(days: &[(NaiveDate, i64)]) -> TokenActivity {
    starting(days, Weekday::Mon)
}

fn drawn(activity: &TokenActivity) -> Vec<(NaiveDate, i64)> {
    activity
        .weeks
        .iter()
        .flat_map(ActivityWeek::drawn)
        .collect()
}

fn on(activity: &TokenActivity, date: NaiveDate) -> Option<i64> {
    drawn(activity)
        .into_iter()
        .find(|day| day.0 == date)
        .map(|day| day.1)
}

#[test]
fn a_year_is_at_most_53_weeks_and_ends_today() {
    for first in [Weekday::Mon, Weekday::Sun] {
        let result = starting(&[(date(2024, 1, 1), 5)], first);
        assert_eq!(result.weeks.len(), 53);
        let drawn = drawn(&result);
        assert_eq!(drawn[0].0, date(2025, 10, 6));
        assert_eq!(drawn.last().unwrap().0, date(2026, 10, 5));
        assert_eq!(drawn.len(), 365);
        assert!(
            result
                .weeks
                .iter()
                .all(|week| week.start.weekday() == first)
        );
    }
    for (first, today) in [
        (Weekday::Sun, date(2032, 2, 29)),
        (Weekday::Mon, date(2032, 2, 29)),
        (Weekday::Mon, date(2028, 2, 29)),
        (Weekday::Sun, date(2028, 3, 5)),
    ] {
        let held = ledgers([(SpendAgent::Codex, ledger(&[(date(2020, 1, 1), 1)], UTC))]);
        let result = TokenActivity::of(&held, UTC.day(today).unwrap(), UTC, first);
        assert!(result.weeks.len() <= 53, "{today}");
        assert_eq!(drawn(&result).last().unwrap().0, today);
    }
}

#[test]
fn older_work_is_outside_and_still_marks_the_first_record() {
    let result = activity(&[(date(2024, 5, 1), 1_000), (date(2026, 3, 3), 7)]);
    assert_eq!((result.total, result.active_days), (7, 1));
    assert_eq!(drawn(&result).len(), 365);
}

#[test]
fn sunday_belongs_to_the_week_the_calendar_puts_it_in() {
    let days = [(date(2026, 10, 4), 50), (date(2026, 10, 5), 100)];
    let monday = activity(&days);
    let [.., before, last] = monday.weeks.as_slice() else {
        panic!("too few weeks");
    };
    assert_eq!((last.days[0].tokens(), last.tokens()), (Some(100), 100));
    assert_eq!((before.days[6].tokens(), before.tokens()), (Some(50), 50));
    let sunday = starting(&days, Weekday::Sun);
    let last = sunday.weeks.last().unwrap();
    assert_eq!(
        (last.days[0].tokens(), last.days[1].tokens()),
        (Some(50), Some(100))
    );
    assert_eq!((last.tokens(), sunday.total), (150, 150));
    assert_eq!(last.range(), Some((date(2026, 10, 4), date(2026, 10, 5))));
}

#[test]
fn a_quiet_day_is_not_an_unrecorded_one() {
    let first = date(2026, 1, 15);
    let result = activity(&[(first, 40), (date(2026, 1, 17), 60)]);
    assert_eq!(on(&result, date(2026, 1, 14)), None);
    assert_eq!(on(&result, first), Some(40));
    assert_eq!(on(&result, date(2026, 1, 16)), Some(0));
    assert_eq!(on(&result, date(2026, 10, 5)), Some(0));
    assert_eq!(on(&result, date(2026, 10, 6)), None);
    let early = &result.weeks[0];
    assert!(!early.has_data() && early.range().is_none());
    assert_eq!(early.days, [ActivityDay::Unrecorded; 7]);
    let column = result
        .weeks
        .iter()
        .find(|week| week.start == date(2026, 1, 12))
        .unwrap();
    assert_eq!(column.days[..3], [ActivityDay::Unrecorded; 3]);
    assert_eq!(column.days[3], ActivityDay::Tokens(40));
    // Nothing at all after today.
    assert_eq!(
        result.weeks.last().unwrap().days[1..],
        [ActivityDay::Outside; 6]
    );
}

#[test]
fn a_change_of_the_clocks_at_midnight_moves_no_day() {
    let cairo = LedgerCalendar::in_zone("Africa/Cairo".parse().unwrap());
    let day = date(2026, 9, 1);
    let held = ledgers([(SpendAgent::ClaudeCode, ledger(&[(day, 70)], cairo))]);
    let result = TokenActivity::of(&held, now(), cairo, Weekday::Mon);
    assert_eq!((on(&result, day), result.total), (Some(70), 70));
}

#[test]
fn nothing_to_draw_is_empty() {
    assert!(TokenActivity::of(&Ledgers::new(), now(), UTC, Weekday::Mon).is_empty());
    assert!(activity(&[(date(2026, 10, 6), 10)]).is_empty());
    assert!(activity(&[(date(2026, 3, 3), 0)]).is_empty());
    let mut statistics = ledger(&[(date(2026, 3, 3), 10)], UTC);
    statistics.origin = LedgerOrigin::ProviderStatistics;
    let held = ledgers([(SpendAgent::ClaudeCode, statistics)]);
    let result = TokenActivity::of(&held, now(), UTC, Weekday::Mon);
    assert!(result.is_empty() && result.points().is_empty());
}

#[test]
fn agents_add_up_and_only_a_contributing_one_makes_it_partial() {
    let march = date(2026, 3, 3);
    let partial = |days: &[(NaiveDate, i64)]| UsageLedger {
        has_partial_counts: true,
        ..ledger(days, UTC)
    };
    let of = |claude, codex| {
        let held = ledgers([(SpendAgent::ClaudeCode, claude), (SpendAgent::Codex, codex)]);
        TokenActivity::of(&held, now(), UTC, Weekday::Mon)
    };
    let result = of(
        ledger(&[(march, 30), (date(2026, 5, 1), 5)], UTC),
        ledger(&[(march, 12), (date(2026, 2, 20), 1)], UTC),
    );
    assert_eq!(
        (on(&result, march), result.total, result.active_days),
        (Some(42), 48, 3)
    );
    assert_eq!(on(&result, date(2026, 2, 19)), None);
    let plain = || ledger(&[(march, 3)], UTC);
    assert!(of(plain(), partial(&[(march, 3)])).has_partial_counts);
    assert!(!of(plain(), partial(&[(date(2023, 1, 1), 3)])).has_partial_counts);
    // A day that no longer fits is left out.
    let full = of(
        ledger(&[(march, i64::MAX)], UTC),
        ledger(&[(march, 1)], UTC),
    );
    assert_eq!((full.total, on(&full, march)), (i64::MAX, Some(i64::MAX)));
    assert!(full.has_partial_counts);
}

#[test]
fn the_running_total_ends_at_the_year_s() {
    let result = activity(&[
        (date(2026, 3, 1), 10),
        (date(2026, 3, 3), 20),
        (date(2026, 9, 1), 5),
    ]);
    let points = result.points();
    assert_eq!(points.len(), drawn(&result).len());
    assert_eq!((points[0].date, points[0].running), (date(2026, 3, 1), 10));
    assert_eq!(points.last().unwrap().running, result.total);
    assert!(
        points.windows(2).all(|pair| {
            pair[0].running <= pair[1].running && pair[0].position < pair[1].position
        })
    );
    // A Sunday, the last row with Monday first.
    assert!((points[0].position.fract() - 6.5 / 7.).abs() < 1e-9);
}

#[test]
fn the_steps_are_quartiles_of_the_days_with_work() {
    let april = |tokens: &[i64]| {
        let days: Vec<_> = (1..)
            .zip(tokens)
            .map(|(day, n)| (date(2026, 4, day), *n))
            .collect();
        activity(&days)
    };
    let result = april(&[10, 20, 30, 40, 50, 60, 70, 80, 0]);
    assert_eq!(result.cuts, [20, 40, 60]);
    assert_eq!(result.step(0), 0);
    let steps = [10, 20, 30, 40, 50, 60, 70, 80].map(|tokens| result.step(tokens));
    assert_eq!(steps, [1, 1, 2, 2, 3, 3, 4, 4]);
    // One huge day leaves the others their steps.
    let result = april(&[100, 200, 300, 400, 500, 600, 700, 1_000_000_000]);
    assert_eq!((result.step(1_000_000_000), result.step(100)), (4, 1));
    assert!(result.step(700) >= 3);
    let one = april(&[9]);
    assert_eq!(
        (one.cuts.as_slice(), one.step(9), one.active_days),
        ([9; 3].as_slice(), 1, 1)
    );
}

#[test]
fn months_are_named_at_their_first_day_unless_too_close() {
    let result = activity(&[(date(2024, 1, 1), 1)]);
    let marks = result.month_marks();
    let months: Vec<_> = marks.iter().map(|mark| mark.date.month()).collect();
    assert_eq!(months, [10, 11, 12, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(marks[0].position, 0.);
    let last = marks.last().unwrap();
    assert_eq!(last.column, result.weeks.len() - 2);
    assert!((last.position - (last.column as f64 + 3. / 7.)).abs() < 1e-9);

    // Three days of October are too few to be named before November.
    let held = ledgers([(
        SpendAgent::ClaudeCode,
        ledger(&[(date(2020, 1, 1), 1)], UTC),
    )]);
    let today = UTC.day(date(2026, 10, 28)).unwrap();
    let marks = TokenActivity::of(&held, today, UTC, Weekday::Mon).month_marks();
    assert_eq!(marks[0].date.month(), 11);
    assert!((marks[0].position - 5. / 7.).abs() < 1e-9);
}

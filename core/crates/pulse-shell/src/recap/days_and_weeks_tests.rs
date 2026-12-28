//! The Mac's `RecapDayWeekTests`: where a day or a week begins and ends, which
//! ones are offered and opened on, and what their cards keep or leave out.
use super::super::{
    data::{Kind, bounds, previous},
    deck::{CardKind, Deck, payback},
    periods::{default_period, offered, switched, week_start},
};
use super::*;
use chrono::{
    NaiveDate, NaiveDateTime, TimeZone,
    Weekday::{Mon, Sat, Sun},
};
use chrono_tz::{America::New_York, America::Santiago, Tz};

fn on(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

fn clock(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> NaiveDateTime {
    on(year, month, day).and_hms_opt(hour, minute, 0).unwrap()
}

fn day_in(year: i32, month: u32, day: u32) -> RecapPeriod {
    RecapPeriod::Day { year, month, day }
}

fn week_in(year: i32, month: u32, day: u32) -> RecapPeriod {
    RecapPeriod::Week { year, month, day }
}

/// How long a period lasts where the clocks of `zone` are kept.
fn hours(period: RecapPeriod, zone: Tz) -> i64 {
    let calendar = LedgerCalendar::in_zone(zone);
    let (start, end) = bounds(period).unwrap();
    (calendar.day(end).unwrap() - calendar.day(start).unwrap()).num_hours()
}

#[test]
fn a_day_is_one_date_and_a_week_seven() {
    assert_eq!(
        bounds(day(10, 18)),
        Some((on(2026, 10, 18), on(2026, 10, 19)))
    );
    assert_eq!(
        bounds(week(10, 12)),
        Some((on(2026, 10, 12), on(2026, 10, 19)))
    );
}

#[test]
fn the_days_the_clocks_change_are_23_and_25_hours_and_a_week_is_still_seven_days() {
    assert_eq!(hours(day(3, 8), New_York), 23);
    assert_eq!(hours(day(11, 1), New_York), 25);
    assert_eq!(hours(day(3, 9), New_York), 24);
    assert_eq!(hours(week(3, 5), New_York), 7 * 24 - 1);
    assert_eq!(hours(week(10, 26), New_York), 7 * 24 + 1);
}

#[test]
fn where_midnight_does_not_exist_the_day_starts_at_its_first_hour() {
    let calendar = LedgerCalendar::in_zone(Santiago);
    let start = calendar.day(on(2026, 9, 6)).unwrap();
    assert_eq!(calendar.local(start), clock(2026, 9, 6, 1, 0));
    assert_eq!(hours(day(9, 6), Santiago), 23);
    // The day before ends where this one begins.
    assert_eq!(hours(day(9, 5), Santiago), 24);
}

#[test]
fn a_date_not_on_the_calendar_names_no_period_and_a_leap_day_does() {
    assert_eq!(bounds(day_in(2026, 2, 30)), None);
    assert_eq!(bounds(week_in(2026, 13, 1)), None);
    assert_eq!(bounds(day_in(2026, 4, 0)), None);
    assert_eq!(bounds(day_in(2026, 2, 29)), None);
    assert!(bounds(day_in(2028, 2, 29)).is_some());
}

#[test]
fn the_period_before_crosses_months_years_and_leap_days() {
    assert_eq!(previous(day(1, 1)), Some(day_in(2025, 12, 31)));
    assert_eq!(previous(day_in(2028, 3, 1)), Some(day_in(2028, 2, 29)));
    assert_eq!(previous(week_in(2027, 1, 3)), Some(week(12, 27)));
    assert_eq!(previous(week(10, 5)), Some(week(9, 28)));
}

#[test]
fn a_week_starts_on_the_first_weekday_asked_for() {
    // 18 October 2026 is a Sunday.
    assert_eq!(week_start(on(2026, 10, 18), Mon), on(2026, 10, 12));
    assert_eq!(week_start(on(2026, 10, 18), Sun), on(2026, 10, 18));
    assert_eq!(week_start(on(2026, 10, 18), Sat), on(2026, 10, 17));
    assert_eq!(week_start(on(2026, 10, 12), Mon), on(2026, 10, 12));
}

#[test]
fn weeks_run_from_the_earliest_records_to_this_one_across_the_year() {
    let weeks = |first| offered(Kind::Week, Some(on(2026, 12, 30)), on(2027, 1, 12), first);
    assert_eq!(
        weeks(Mon),
        [week_in(2027, 1, 11), week_in(2027, 1, 4), week(12, 28)]
    );
    assert_eq!(
        weeks(Sun),
        [week_in(2027, 1, 10), week_in(2027, 1, 3), week(12, 27)]
    );
    assert_eq!(
        offered(Kind::Week, None, on(2027, 1, 12), Mon),
        [week_in(2027, 1, 11)]
    );
}

#[test]
fn days_run_back_to_the_earliest_record_each_once() {
    assert_eq!(
        offered(Kind::Day, Some(on(2026, 3, 7)), on(2026, 3, 9), Mon),
        [day(3, 9), day(3, 8), day(3, 7)]
    );
    assert_eq!(
        offered(Kind::Day, Some(on(2026, 10, 31)), on(2026, 11, 2), Mon),
        [day(11, 2), day(11, 1), day(10, 31)]
    );
}

#[test]
fn a_day_opens_on_yesterday_until_five_and_never_before_the_records() {
    let opens = |first, now| default_period(Kind::Day, first, now, Mon);
    let first = Some(on(2026, 1, 1));
    assert_eq!(opens(first, clock(2026, 10, 18, 4, 59)), day(10, 17));
    assert_eq!(opens(first, clock(2026, 10, 18, 5, 0)), day(10, 18));
    assert_eq!(
        opens(Some(on(2026, 10, 18)), clock(2026, 10, 18, 3, 0)),
        day(10, 18)
    );
    assert_eq!(opens(None, clock(2026, 1, 1, 2, 0)), day_in(2025, 12, 31));
}

#[test]
fn a_week_opens_on_last_week_during_its_first_day() {
    let opens = |first, now, weekday| default_period(Kind::Week, first, now, weekday);
    assert_eq!(opens(None, clock(2026, 10, 12, 20, 0), Mon), week(10, 5));
    assert_eq!(opens(None, clock(2026, 10, 13, 8, 0), Mon), week(10, 12));
    assert_eq!(opens(None, clock(2026, 10, 18, 8, 0), Sun), week(10, 11));
    // Records from this Monday: last week is not offered.
    assert_eq!(
        opens(Some(on(2026, 10, 12)), clock(2026, 10, 12, 20, 0), Mon),
        week(10, 12)
    );
}

#[test]
fn switching_kind_keeps_the_last_day_the_period_has_had() {
    let to = |period, kind| {
        switched(
            period,
            kind,
            Some(on(2025, 3, 1)),
            clock(2026, 10, 14, 12, 0),
            Mon,
        )
    };
    assert_eq!(to(day(10, 14), Kind::Week), week(10, 12));
    // A running week's last day so far is today.
    assert_eq!(to(week(10, 12), Kind::Day), day(10, 14));
    assert_eq!(to(week(9, 28), Kind::Day), day(10, 4));
    assert_eq!(
        to(week(9, 28), Kind::Month),
        RecapPeriod::Month {
            year: 2026,
            month: 10
        }
    );
    assert_eq!(to(SEPTEMBER, Kind::Week), week(9, 28));
    assert_eq!(to(SEPTEMBER, Kind::Day), day(9, 30));
    assert_eq!(to(RecapPeriod::Year(2026), Kind::Week), week(10, 12));
    assert_eq!(
        to(day_in(2025, 12, 31), Kind::Year),
        RecapPeriod::Year(2025)
    );
}

#[test]
fn day_and_week_keys_come_back_as_they_went() {
    assert_eq!(day(10, 18).key(), "2026-10-18");
    assert_eq!(week(10, 12).key(), "week-2026-10-12");
    assert_eq!(RecapPeriod::from_key("2026-10-18"), Some(day(10, 18)));
    assert_eq!(RecapPeriod::from_key("week-2026-10-12"), Some(week(10, 12)));
    for key in ["2026-02-30", "week-2026-10", "week-2026"] {
        assert_eq!(RecapPeriod::from_key(key), None, "{key}");
    }
}

#[test]
fn a_day_holds_its_own_quarter_hours_and_none_of_its_neighbours() {
    let ledgers = claude(&[
        (at(10, 4, 23), 1_000),
        (at(10, 5, 0), 100),
        (at(10, 5, 23), 100),
        (at(10, 6, 0), 1_000),
    ]);
    let recap = build(day(10, 5), &ledgers, at(10, 18, 12));
    assert_eq!(recap.tokens, 200);
    assert_eq!(recap.days.len(), 1);
    assert!(!recap.in_progress);
    assert_eq!(recap.previous_tokens, Some(1_000));
    assert!(recap.months.is_empty());
}

#[test]
fn the_day_the_clocks_go_forward_keeps_both_of_its_ends() {
    let calendar = LedgerCalendar::in_zone(New_York);
    let local = |day, hour, minute| {
        New_York
            .with_ymd_and_hms(2026, 3, day, hour, minute, 0)
            .unwrap()
            .to_utc()
    };
    let records: Vec<_> = [
        (local(8, 0, 30), 10),
        (local(8, 23, 30), 20),
        (local(9, 0, 0), 400),
    ]
    .iter()
    .map(|(at, tokens)| record(*at, "claude", input(*tokens)))
    .collect();
    let ledger = pulse_spend::ledger::build(
        &records,
        &prices(),
        SpendAgent::ClaudeCode.id(),
        None,
        calendar,
        LedgerOrigin::LocalTranscripts,
    );
    let ledgers: Ledgers = [(SpendAgent::ClaudeCode, Arc::new(ledger))]
        .into_iter()
        .collect();
    let recap = Recap::build(day(3, 8), &ledgers, &prices(), local(20, 12, 0), calendar).unwrap();
    assert_eq!(recap.tokens, 30);
    assert_eq!(recap.days.len(), 1);
}

#[test]
fn a_running_week_is_set_against_the_same_days_and_a_finished_one_against_all() {
    let ledgers = claude(&[
        (at(10, 5, 12), 10),
        (at(10, 7, 12), 20),
        (at(10, 8, 12), 900),
        (at(10, 12, 12), 100),
        (at(10, 14, 12), 50),
    ]);
    let running = build(week(10, 12), &ledgers, at(10, 14, 12));
    assert!(running.in_progress);
    assert_eq!(running.days.len(), 3);
    assert_eq!(running.tokens, 150);
    assert_eq!(running.previous_tokens, Some(30));
    assert_eq!(running.active_days, 2);

    let finished = build(week(10, 12), &ledgers, at(10, 25, 12));
    assert!(!finished.in_progress);
    assert_eq!(finished.days.len(), 7);
    assert_eq!(finished.previous_tokens, Some(930));
    assert_eq!(finished.previous_days, Some(7));
}

/// Work on every day of two weeks of September but one.
fn fortnight() -> Ledgers {
    let events: Vec<_> = (7..=20)
        .filter(|day| *day != 16)
        .map(|day| (at(9, day, 23), 1_000_000))
        .collect();
    claude(&events)
}

#[test]
fn a_day_and_a_week_have_no_calendar_card_and_a_day_no_streak() {
    use CardKind::*;
    let words = english();
    let format = format(&words);
    let ledgers = fortnight();

    let one = build(day(9, 17), &ledgers, at(10, 20, 12));
    let deck = Deck::new(&one, &format, Some(200.), false);
    assert_eq!(deck.cards, [Poster, Opener, Timetable, Payback, Scorecard]);
    assert_eq!(deck.streak(), None);
    assert_eq!(deck.tokens_per_day(), None);
    let cards = deck.draw();
    let poster = cards[0].poster.as_ref().unwrap();
    assert!(poster.calendar.is_none() && poster.week.is_none());
    assert!(poster.busiest.is_none() && poster.streak.is_none());
    assert_eq!(poster.kicker, "On Sep 17, you and AI worked through");
    assert_eq!(poster.label, "THU, SEP 17, 2026");
    assert_eq!(poster.summary, "1 session");
    let opener = cards[1].opener.as_ref().unwrap();
    assert_eq!(
        (opener.big.as_str(), opener.weekday.as_str()),
        ("17", "Thu")
    );
    assert_eq!(opener.lead.as_ref().unwrap().note, "Top tool");
    assert!(opener.roster.rows[0].marks.is_empty());
    assert_eq!(opener.roster.note, "Tokens · token share");
    assert!(cards[2].timetable.as_ref().unwrap().week.is_none());
    let paid = cards[3].payback.as_ref().unwrap();
    assert!(paid.daily.is_none());
    assert!(
        paid.tiles
            .iter()
            .all(|tile| tile.label != "Most expensive day")
    );
    assert!(paid.notes.iter().any(|note| note.contains("prorated")));
    let score = cards[4].scorecard.as_ref().unwrap();
    assert!(score.strip.is_none());
    assert_eq!(score.headline[0][0].text, "That was your day.");
    assert_eq!(score.closing, "See you tomorrow");
    assert!(score.cells.iter().all(|cell| cell.label != "Active days"));
    assert_eq!(cards[4].stamp, "NO. 2026·09·17");
    assert_eq!(cards[4].file, "pulse-recap-2026-09-17-05-scorecard.png");

    let seven = build(week(9, 14), &ledgers, at(10, 20, 12));
    let deck = Deck::new(&seven, &format, Some(200.), false);
    assert_eq!(deck.cards, [Poster, Opener, Timetable, Payback, Scorecard]);
    assert!(deck.streak().is_some());
    let cards = deck.draw();
    let poster = cards[0].poster.as_ref().unwrap();
    let strip = poster.week.as_ref().unwrap();
    assert_eq!(strip.headings[0], "Mon");
    assert_eq!(strip.cells.len(), 7);
    assert_eq!(strip.cells[2].kind, "quiet");
    assert_eq!(cards[1].opener.as_ref().unwrap().big, "14–20");
    let days = cards[2].timetable.as_ref().unwrap().week.as_ref().unwrap();
    assert_eq!(days.note, "Busiest: Mon");
    assert_eq!(days.bars[2].fraction, None);
    assert_eq!(
        cards[3]
            .payback
            .as_ref()
            .unwrap()
            .daily
            .as_ref()
            .unwrap()
            .axis
            .len(),
        7
    );
    let score = cards[4].scorecard.as_ref().unwrap();
    let strip = score.strip.as_ref().unwrap();
    assert_eq!((strip.bars.len(), strip.axis.len()), (7, 7));
    assert_eq!(score.headline[0][0].text, "That was your week.");
    assert_eq!(cards[4].stamp, "NO. 2026·09·14–20");
}

#[test]
fn a_day_still_running_has_no_change_chip_and_a_finished_one_has() {
    let words = english();
    let format = format(&words);
    let ledgers = fortnight();
    let running = build(day(9, 17), &ledgers, at(9, 17, 23));
    assert!(running.in_progress);
    assert_eq!(Deck::new(&running, &format, None, false).change(), None);
    let finished = build(day(9, 18), &ledgers, at(10, 20, 12));
    let change = Deck::new(&finished, &format, None, false).change().unwrap();
    assert_eq!(change.versus, "vs the day before");
}

#[test]
fn a_running_week_draws_its_days_to_come_as_such() {
    let words = english();
    let format = format(&words);
    let recap = build(week(9, 14), &fortnight(), at(9, 16, 12));
    let deck = Deck::new(&recap, &format, None, false);
    assert_eq!(deck.change().unwrap().versus, "vs the same days last week");
    assert_eq!(deck.closing(), "Check back when the week is over");
    let cards = deck.draw();
    let marks = &cards[1].opener.as_ref().unwrap().roster.rows[0].marks;
    assert_eq!(marks.len(), 7);
    assert!(marks[3..].iter().all(|mark| mark == "toCome"));
    let strip = cards.last().unwrap().scorecard.as_ref().unwrap();
    let bars = &strip.strip.as_ref().unwrap().bars;
    assert!(bars[3..].iter().all(|bar| bar.tone == "future"));
    let cells = &cards[0]
        .poster
        .as_ref()
        .unwrap()
        .week
        .as_ref()
        .unwrap()
        .cells;
    assert!(cells[3..].iter().all(|cell| cell.kind == "toCome"));
}

#[test]
fn the_plan_price_is_prorated_by_day() {
    let ledgers = claude(&[
        (at(9, 1, 9), 1_000_000),
        (at(9, 29, 9), 1_000_000),
        (at(10, 18, 9), 1_000_000),
    ]);
    let months = |period, now| {
        payback(&build(period, &ledgers, now), Some(31.))
            .unwrap()
            .months
    };
    let later = at(11, 20, 12);
    assert!((months(day(10, 18), later) - 1. / 31.).abs() < 1e-9);
    // Three days of September and four of October.
    assert!((months(week(9, 28), later) - (3. / 30. + 4. / 31.)).abs() < 1e-9);
    assert!((months(week(9, 28), at(9, 29, 12)) - 2. / 30.).abs() < 1e-9);
}

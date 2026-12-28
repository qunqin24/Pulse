//! The Mac's expectations (`RecapTests`, `RecapDeckTests`, `RecapFormatTests`)
//! over invented records.
use super::{
    cards::Ruler,
    data::{Persona, Recap, earliest, streaks},
    deck::{CardKind, Deck, cards, payback},
    format::{Format, multiple, percent},
    periods::{default_period, listed, offered, switched},
    *,
};
use chrono::{NaiveDate, NaiveDateTime, TimeZone, Utc, Weekday::Mon};
use pulse_engine::{
    ModelPrice, PriceTable, TokenTally,
    money::{DisplayCurrency, Money, Rates},
    recap_notice::RecapPeriod,
    usage_ledger::{LedgerCalendar, LedgerOrigin},
};
use pulse_model::Instant;
use pulse_spend::{AgentUsageRecord, Ledgers, SpendAgent};
use std::sync::Arc;

pub fn at(month: u32, day: u32, hour: u32) -> Instant {
    Utc.with_ymd_and_hms(2026, month, day, hour, 0, 0).unwrap()
}

pub fn day(month: u32, day: u32) -> RecapPeriod {
    RecapPeriod::Day {
        year: 2026,
        month,
        day,
    }
}

pub fn week(month: u32, day: u32) -> RecapPeriod {
    RecapPeriod::Week {
        year: 2026,
        month,
        day,
    }
}

pub fn date(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, month, day).unwrap()
}

/// Dollars per million tokens, chosen so each kind is visible.
pub fn prices() -> PriceTable {
    let price = |name: &str, input, output, cache_read| {
        (
            name.to_owned(),
            ModelPrice {
                input,
                output,
                cache_read,
                name: Some(name.to_owned()),
                ..ModelPrice::default()
            },
        )
    };
    [
        price("claude", 3., 15., Some(0.3)),
        price("gpt", 2., 8., Some(0.5)),
    ]
    .into_iter()
    .collect()
}

pub fn record(at: Instant, model: &str, tally: TokenTally) -> AgentUsageRecord {
    AgentUsageRecord {
        timestamp: at,
        model: model.into(),
        tally,
        session_id: Some(format!("{}-{model}", at.timestamp())),
        title: Some("A task".into()),
        project: Some("/home/sample/app".into()),
        ..AgentUsageRecord::default()
    }
}

pub fn input(tokens: i64) -> TokenTally {
    TokenTally {
        input: tokens,
        ..TokenTally::default()
    }
}

pub fn ledgers_of(agents: &[(SpendAgent, Vec<AgentUsageRecord>)]) -> Ledgers {
    agents
        .iter()
        .map(|(agent, records)| {
            let ledger = pulse_spend::ledger::build(
                records,
                &prices(),
                agent.id(),
                None,
                LedgerCalendar::utc(),
                LedgerOrigin::LocalTranscripts,
            );
            (*agent, Arc::new(ledger))
        })
        .collect()
}

pub fn claude(events: &[(Instant, i64)]) -> Ledgers {
    let records = events
        .iter()
        .map(|(at, tokens)| record(*at, "claude", input(*tokens)))
        .collect();
    ledgers_of(&[(SpendAgent::ClaudeCode, records)])
}

fn build(period: RecapPeriod, ledgers: &Ledgers, now: Instant) -> Recap {
    Recap::build(period, ledgers, &prices(), now, LedgerCalendar::utc()).unwrap()
}

const OCTOBER: RecapPeriod = RecapPeriod::Month {
    year: 2026,
    month: 10,
};
const SEPTEMBER: RecapPeriod = RecapPeriod::Month {
    year: 2026,
    month: 9,
};

fn english() -> Words {
    Words::new("en")
}

fn dollars() -> Money {
    Money {
        currency: DisplayCurrency::Usd,
        rates: Rates::default(),
        manual: Rates::default(),
    }
}

fn format(words: &Words) -> Format<'_> {
    Format {
        words,
        money: dollars(),
        clock24: true,
    }
}

#[test]
fn a_month_holds_its_own_days_and_nothing_from_either_neighbour() {
    let ledgers = claude(&[
        (at(8, 31, 23), 1),
        (at(9, 1, 0), 10),
        (at(9, 30, 23), 100),
        (at(10, 1, 0), 1000),
    ]);
    let recap = build(SEPTEMBER, &ledgers, at(10, 20, 12));
    assert_eq!(recap.tokens, 110);
    assert_eq!(recap.elapsed_days, 30);
    assert_eq!(recap.active_days, 2);
    assert!(!recap.in_progress);
}

#[test]
fn a_running_month_ends_today_and_is_set_against_the_same_days() {
    let ledgers = claude(&[
        (at(9, 2, 10), 100),
        (at(9, 20, 10), 900),
        (at(10, 3, 10), 200),
    ]);
    let recap = build(OCTOBER, &ledgers, at(10, 5, 12));
    assert!(recap.in_progress);
    assert_eq!(recap.elapsed_days, 5);
    assert_eq!(recap.days.len(), 5);
    assert_eq!(recap.previous_days, Some(4), "from the first record");
    assert_eq!(recap.previous_tokens, Some(100));

    let finished = build(SEPTEMBER, &ledgers, at(10, 5, 12));
    assert_eq!(finished.previous_tokens, None, "nothing before the records");
    assert_eq!(finished.records_begin, Some(date(9, 2)));
    assert_eq!(finished.observed_days(), 29);
}

#[test]
fn a_period_to_come_is_empty_and_has_no_cards() {
    let recap = build(
        RecapPeriod::Month {
            year: 2026,
            month: 12,
        },
        &claude(&[(at(9, 1, 1), 5)]),
        at(10, 5, 12),
    );
    assert!(recap.is_empty());
    assert!(cards(&recap, false).is_empty());
}

#[test]
fn a_year_has_twelve_months_and_those_to_come_are_not_zero() {
    let ledgers = claude(&[(at(5, 10, 9), 500), (at(9, 1, 9), 700)]);
    let recap = build(RecapPeriod::Year(2026), &ledgers, at(10, 5, 12));
    assert_eq!(recap.months.len(), 12);
    assert_eq!(recap.months[8].tokens, 700);
    assert!(recap.is_month_unrecorded(0), "before the first record");
    assert!(!recap.is_month_unrecorded(4));
    assert!(recap.is_month_unrecorded(11), "to come");
    let bars = recap.cost_bars().unwrap();
    assert_eq!(bars[0], None);
    assert_eq!(bars[5], Some(0.), "a quiet month is a real zero");
}

#[test]
fn the_earliest_record_is_not_before_2020() {
    let ledgers = claude(&[(Utc.with_ymd_and_hms(1970, 1, 1, 0, 0, 0).unwrap(), 1)]);
    assert_eq!(
        earliest(&ledgers, LedgerCalendar::utc()),
        NaiveDate::from_ymd_opt(2020, 1, 1)
    );
}

#[test]
fn no_price_means_no_money_and_a_part_price_is_a_floor() {
    let unpriced = ledgers_of(&[(
        SpendAgent::ClaudeCode,
        vec![record(at(9, 3, 9), "nobody", input(100))],
    )]);
    let recap = build(SEPTEMBER, &unpriced, at(10, 20, 12));
    assert_eq!(recap.cost, None);
    assert_eq!(recap.cache_savings, None);
    assert!(payback(&recap, Some(200.)).is_none());

    let part = ledgers_of(&[(
        SpendAgent::ClaudeCode,
        vec![
            record(at(9, 3, 9), "nobody", input(100)),
            record(at(9, 4, 9), "claude", input(1_000_000)),
        ],
    )]);
    let recap = build(SEPTEMBER, &part, at(10, 20, 12));
    assert_eq!(recap.cost, Some(3.));
    assert_eq!(recap.unpriced_tokens, 100);
    let words = english();
    let format = format(&words);
    let deck = Deck::new(&recap, &format, Some(1.), false);
    assert!(deck.cost_is_floor());
    assert!(deck.cards.contains(&CardKind::Payback));
}

#[test]
fn cache_savings_are_reads_at_the_input_rate_less_what_they_cost() {
    let tally = TokenTally {
        input: 1_000_000,
        cache_read: 9_000_000,
        ..TokenTally::default()
    };
    let ledgers = ledgers_of(&[(
        SpendAgent::ClaudeCode,
        vec![record(at(9, 3, 9), "claude", tally)],
    )]);
    let recap = build(SEPTEMBER, &ledgers, at(10, 20, 12));
    assert!((recap.cache_savings.unwrap() - 9. * (3. - 0.3)).abs() < 1e-9);
    assert!((recap.cache_hit_rate.unwrap() - 0.9).abs() < 1e-9);
}

#[test]
fn a_persona_is_a_plain_majority() {
    let hours = |held: &[(usize, i64)]| {
        let mut hours = vec![0; 24];
        for (hour, tokens) in held {
            hours[*hour] = *tokens;
        }
        hours
    };
    assert_eq!(
        Persona::of(&hours(&[(22, 6), (12, 4)])),
        Some(Persona::NightOwl)
    );
    assert_eq!(
        Persona::of(&hours(&[(22, 5), (12, 5)])),
        Some(Persona::AllDay)
    );
    assert_eq!(
        Persona::of(&hours(&[(6, 6), (12, 4)])),
        Some(Persona::EarlyBird)
    );
    assert_eq!(
        Persona::of(&hours(&[(11, 6), (20, 4)])),
        Some(Persona::DayShift)
    );
    assert_eq!(Persona::of(&hours(&[])), None);
}

#[test]
fn work_past_midnight_is_one_late_night() {
    let ledgers = claude(&[(at(9, 3, 23), 10), (at(9, 4, 1), 10), (at(9, 6, 20), 10)]);
    let recap = build(SEPTEMBER, &ledgers, at(10, 20, 12));
    assert_eq!(recap.late_nights, 1);
    assert_eq!(recap.latest_minute, Some(25 * 60));
    let words = english();
    assert_eq!(format(&words).clock_time(25 * 60), "01:00");
}

#[test]
fn the_busiest_day_is_the_earliest_and_streaks_are_the_periods_own() {
    let ledgers = claude(&[
        (at(9, 1, 9), 5),
        (at(9, 2, 9), 9),
        (at(9, 3, 9), 9),
        (at(9, 30, 9), 1),
    ]);
    let recap = build(SEPTEMBER, &ledgers, at(10, 20, 12));
    assert_eq!(recap.busiest_day.as_ref().unwrap().date, date(9, 2));
    assert_eq!((recap.current_streak, recap.longest_streak), (1, 3));
    // A quiet today does not end a running period's run.
    assert_eq!(streaks(&recap.days[..4], true), (3, 3));
    assert_eq!(streaks(&recap.days[..4], false), (0, 3));
}

#[test]
fn a_full_month_and_a_full_year_have_their_cards_in_order() {
    let ledgers = claude(&[(at(9, 3, 9), 1_000_000)]);
    let month = build(SEPTEMBER, &ledgers, at(10, 20, 12));
    use CardKind::*;
    assert_eq!(
        cards(&month, true),
        [Poster, Opener, Calendar, Timetable, Payback, Scorecard]
    );
    let year = build(RecapPeriod::Year(2026), &ledgers, at(10, 20, 12));
    assert_eq!(
        cards(&year, false),
        [Poster, Opener, YearCalendar, Months, Timetable, Scorecard]
    );
}

#[test]
fn a_running_period_pays_by_the_days_gone_and_from_the_first_record() {
    let ledgers = claude(&[(at(9, 1, 9), 1_000_000), (at(10, 1, 9), 1_000_000)]);
    let finished = build(SEPTEMBER, &ledgers, at(10, 5, 12));
    assert_eq!(payback(&finished, Some(30.)).unwrap().months, 1.);
    let running = build(OCTOBER, &ledgers, at(10, 5, 12));
    assert!((payback(&running, Some(31.)).unwrap().paid() - 5.).abs() < 1e-9);
    // 1 September to 5 October, of the year's 365 days.
    let year = build(RecapPeriod::Year(2026), &ledgers, at(10, 5, 12));
    assert!((payback(&year, Some(10.)).unwrap().months - 12. * 35. / 365.).abs() < 1e-9);
    assert!(payback(&year, None).is_none());
    assert!(payback(&year, Some(0.)).is_none());
}

#[test]
fn a_price_is_read_strictly() {
    for (typed, value) in [
        ("200", 200.),
        (" $20.5 ", 20.5),
        ("20,5", 20.5),
        ("1,200", 1200.),
        ("10,000.00", 10_000.),
    ] {
        assert_eq!(price_typed(typed), Price::Amount(value), "{typed}");
    }
    for typed in ["", "0", "0.00"] {
        assert_eq!(price_typed(typed), Price::None, "{typed}");
    }
    for typed in ["twenty", "-3", "1.234", "10001", "1,20,0", "1e3", "$", ".5"] {
        assert_eq!(price_typed(typed), Price::Refused, "{typed}");
    }
    assert_eq!(price_text(Some(200.), "en"), "200");
    assert_eq!(price_text(Some(20.5), "ru"), "20,5");
    assert_eq!(price_text(Some(-1.), "en"), "");
}

/// Noon, past the hour at which a night ends.
fn noon(month: u32, day: u32) -> NaiveDateTime {
    date(month, day).and_hms_opt(12, 0, 0).unwrap()
}

#[test]
fn the_window_opens_on_the_finished_period_in_its_first_week() {
    use super::data::Kind::{Month, Year};
    let month = |month| RecapPeriod::Month { year: 2026, month };
    let opens = |kind, first, today| default_period(kind, first, today, Mon);
    assert_eq!(opens(Month, None, noon(10, 7)), month(9));
    let first = Some(date(1, 1));
    assert_eq!(opens(Month, first, noon(10, 7)), month(9));
    assert_eq!(opens(Month, first, noon(10, 8)), month(10));
    // Never before the first record.
    assert_eq!(opens(Month, Some(date(10, 2)), noon(10, 7)), month(10));
    assert_eq!(
        opens(Year, first, noon(1, 7)),
        RecapPeriod::Year(2026),
        "the records begin this year"
    );
    assert_eq!(
        offered(Month, Some(date(8, 20)), date(10, 7), Mon),
        [month(10), month(9), month(8)]
    );
    assert_eq!(
        listed(month(3), Some(date(8, 20)), date(10, 7), Mon),
        [month(10), month(9), month(8), month(3)]
    );
    assert_eq!(
        switched(RecapPeriod::Year(2026), Month, None, noon(10, 7), Mon),
        month(10)
    );
    assert_eq!(
        switched(month(3), Year, None, noon(10, 7), Mon),
        RecapPeriod::Year(2026)
    );
}

#[test]
fn figures_are_written_as_the_cards_print_them() {
    let words = english();
    let en = format(&words);
    assert_eq!(en.tokens(8_400_000).text(), "8.4M");
    assert_eq!(en.money(1342.4), "$1,342");
    assert_eq!(en.money(3.4), "$3.40");
    assert_eq!(percent(0.004), "<1%");
    assert_eq!(percent(0.0), "0%");
    assert_eq!(multiple(0.01), "<0.1");
    assert_eq!(multiple(6.71), "6.7");
    assert_eq!(multiple(42.2), "42");
    assert_eq!(en.hour(23).text(), "23:00");
    let twelve = Format {
        clock24: false,
        ..format(&words)
    };
    assert_eq!(twelve.hour_label(23), "11 PM");
    assert_eq!(twelve.clock_time(134), "2:14 AM");
    assert_eq!(en.day_range(date(9, 21), date(9, 27)), "9/21–9/27");
    assert_eq!(en.list(&["a", "b", "c"]), "a, b, and c");
    assert_eq!(en.days(1), "1 day");
    assert_eq!(en.days(6), "6 days");

    let words = Words::new("zh-CN");
    let zh = format(&words);
    assert_eq!(zh.tokens(62_400_000).text(), "6,240万");
    assert_eq!(zh.month_name(9), "九月");
    assert_eq!(zh.year_name(2026), "2026年");

    let ruler = Ruler::new(410.);
    assert_eq!((ruler.step, ruler.ticks), (200., 6));
    assert_eq!(ruler.maximum(), 600.);
}

/// Two agents and a priced half year, as far as `now`.
fn busy() -> Ledgers {
    let mut claude = Vec::new();
    let mut codex = Vec::new();
    for day in 0..120 {
        let when = at(6, 1, 0) + chrono::TimeDelta::days(day);
        if day % 9 == 4 {
            continue;
        }
        claude.push(record(
            when + chrono::TimeDelta::hours(23),
            "claude",
            TokenTally {
                input: 100_000 + day * 1000,
                cache_read: 2_000_000,
                output: 40_000,
                ..TokenTally::default()
            },
        ));
        codex.push(record(
            when + chrono::TimeDelta::hours(10),
            if day % 5 == 0 { "nobody" } else { "gpt" },
            input(70_000),
        ));
    }
    ledgers_of(&[(SpendAgent::ClaudeCode, claude), (SpendAgent::Codex, codex)])
}

#[test]
fn every_card_is_drawn_in_every_language() {
    let ledgers = busy();
    for culture in ["en", "zh-CN", "zh-TW", "ja", "ko", "ru"] {
        let words = Words::new(culture);
        for period in [day(9, 17), week(9, 14), SEPTEMBER, RecapPeriod::Year(2026)] {
            let recap = build(period, &ledgers, at(10, 20, 12));
            let cards = draw(&recap, &words, dollars(), true, Some(200.), true);
            assert_eq!(cards[0].id, "poster", "{culture}");
            assert_eq!(cards.last().unwrap().id, "scorecard");
            let text = serde_json::to_string(&cards).unwrap();
            for left in [
                "%@",
                "%1$@",
                "%2$@",
                "\u{E000}",
                "\u{E001}",
                "Mac",
                "/home/sample",
            ] {
                assert!(!text.contains(left), "{culture}: {left}");
            }
            // Hidden names are numbered.
            assert!(!text.contains("\"app\""), "{culture}");
            for card in &cards {
                let drawn = [
                    card.poster.is_some(),
                    card.opener.is_some(),
                    card.calendar.is_some(),
                    card.year_calendar.is_some(),
                    card.months.is_some(),
                    card.timetable.is_some(),
                    card.payback.is_some(),
                    card.scorecard.is_some(),
                ];
                assert_eq!(drawn.iter().filter(|d| **d).count(), 1, "{}", card.id);
            }
        }
    }
}

#[test]
fn the_cards_say_what_the_mac_says() {
    let words = english();
    let ledgers = busy();
    let recap = build(SEPTEMBER, &ledgers, at(10, 20, 12));
    let cards = draw(&recap, &words, dollars(), true, Some(200.), false);
    let poster = cards[0].poster.as_ref().unwrap();
    assert_eq!(poster.label, "SEPTEMBER 2026");
    assert_eq!(poster.kicker, "In September, you and AI worked through");
    assert!(poster.summary.starts_with("Active "), "{}", poster.summary);
    assert_eq!(poster.change.as_ref().unwrap().versus, "per day vs August");
    assert_eq!(cards[0].file, "pulse-recap-2026-09-01-poster.png");
    assert_eq!(cards[0].caption, "Overview");
    assert_eq!(cards[1].page, "01 / 05");
    assert_eq!(
        cards[0].footnotes[0],
        "Counted from this PC's local records · money estimated at API prices"
    );
    let score = cards.last().unwrap().scorecard.as_ref().unwrap();
    assert_eq!(score.headline[0][0].text, "That was");
    assert_eq!(
        score.headline[1]
            .iter()
            .map(|part| (part.text.as_str(), part.strong))
            .collect::<Vec<_>>(),
        [("your ", false), ("September", true), (".", false)]
    );
    assert_eq!(score.closing, "See you in October");
}

/// Every record of `windows/PulseSettings/Recap.cs` names the fields that are
/// sent. A record no card of the samples has would not be checked, so each
/// must turn up.
#[test]
fn the_window_reads_every_field() {
    const RECORDS: &str = include_str!("../../../../../windows/PulseSettings/Recap.cs");
    let records = RECORDS.replace("internal sealed record", "public sealed record");
    let words = english();
    let ledgers = busy();
    let mut seen = std::collections::BTreeSet::new();
    let year = RecapPeriod::Year(2026);
    for (period, now) in [
        (day(9, 17), at(10, 20, 12)),
        (week(9, 14), at(10, 20, 12)),
        (SEPTEMBER, at(10, 20, 12)),
        (year, at(10, 20, 12)),
    ] {
        let recap = build(period, &ledgers, now);
        let mut view = super::frame(&words, super::data::kind(period));
        view.cards = draw(&recap, &words, dollars(), true, Some(200.), false);
        let sent = serde_json::to_value(&view).unwrap();
        walk("RecapView", &sent, &records, &mut seen);
    }
    for name in records.split("public sealed record ").skip(1) {
        let name = name.split('(').next().unwrap();
        assert!(seen.contains(name) || name == "RecapMessage", "{name}");
    }
}

/// Checks a value against its record, and what it holds against the records
/// the fields are declared with.
fn walk<'a>(
    record: &'a str,
    value: &serde_json::Value,
    records: &'a str,
    seen: &mut std::collections::BTreeSet<&'a str>,
) {
    crate::view::tests::same_fields(records, record, value);
    seen.insert(record);
    let declared = records
        .split(&format!("public sealed record {record}("))
        .nth(1)
        .unwrap()
        .split(')')
        .next()
        .unwrap();
    for field in declared.split(',') {
        let mut parts = field.split_whitespace().rev();
        let (name, kind) = (parts.next().unwrap(), parts.next().unwrap());
        let name = name[..1].to_lowercase() + &name[1..];
        let kind = kind.trim_end_matches('?');
        // `List<List<RecapSegment>>` and the like: the record inside.
        let inner = kind
            .rsplit('<')
            .next()
            .unwrap()
            .trim_end_matches(['>', '?']);
        if !inner.starts_with("Recap") {
            continue;
        }
        let mut held = vec![&value[&name]];
        while let Some(one) = held.pop() {
            match one {
                serde_json::Value::Array(all) => held.extend(all),
                serde_json::Value::Object(_) => walk(inner, one, records, seen),
                _ => {}
            }
        }
    }
}

#[test]
fn a_morning_that_runs_on_is_not_the_night_before() {
    for (from, to, latest, nights) in [
        (4, 8, 480, 0),
        (3, 5, 300, 0),
        (4, 4, 1680, 1),
        (2, 6, 1800, 1),
        (1, 13, 780, 0),
    ] {
        let hours: Vec<_> = (from..=to).map(|hour| (at(10, 3, hour), 100)).collect();
        let recap = build(OCTOBER, &claude(&hours), at(10, 20, 12));
        assert_eq!(recap.latest_minute, Some(latest), "{from} to {to}");
        assert_eq!(recap.late_nights, nights, "{from} to {to}");
    }
}

#[path = "days_and_weeks_tests.rs"]
mod days_and_weeks;

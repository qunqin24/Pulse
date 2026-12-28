use super::*;
use crate::recap::tests::{at, claude, date, input, ledgers_of, prices, record};
use pulse_engine::{PriceTable, usage_ledger::LedgerOrigin};
use pulse_spend::AgentUsageRecord;
use serde_json::Value;
use std::sync::Arc;

fn story(ledgers: &Ledgers, now: Instant) -> Option<YearStory> {
    let calendar = LedgerCalendar::utc();
    let recap = Recap::build(RecapPeriod::Year(2026), ledgers, &prices(), now, calendar)?;
    YearStory::build(&recap, ledgers, None, "zh-Hans", now, calendar)
}

fn ended() -> Instant {
    chrono::DateTime::from_timestamp(1_798_977_600, 0).unwrap()
}

#[test]
fn it_is_offered_in_december_and_to_the_end_of_january() {
    let year = |month, day| offered(date(month, day));
    assert_eq!(year(11, 30), None);
    assert_eq!(year(12, 1), Some(2026));
    assert_eq!(year(12, 31), Some(2026));
    assert_eq!(year(1, 1), Some(2025));
    assert_eq!(year(1, 30), Some(2025));
    assert_eq!(year(1, 31), None);
}

#[test]
fn a_year_without_usage_has_no_story() {
    assert_eq!(story(&Ledgers::new(), ended()), None);
}

/// Numbers are compared as numbers: Swift writes a whole one without ".0".
fn same(ours: &Value, theirs: &Value, path: &str) {
    match (ours, theirs) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!((a - b).abs() <= b.abs() * 1e-12, "{path}: {a}, not {b}");
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: {ours} for {theirs}");
            for (at, (a, b)) in a.iter().zip(b).enumerate() {
                same(a, b, &format!("{path}[{at}]"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let names =
                |map: &serde_json::Map<String, Value>| map.keys().cloned().collect::<BTreeSet<_>>();
            assert_eq!(names(a), names(b), "{path}");
            for (name, a) in a {
                same(a, &b[name], &format!("{path}.{name}"));
            }
        }
        _ => assert_eq!(ours, theirs, "{path}"),
    }
}

/// `YearStoryTests.shared` writes the stories in this file.
#[test]
fn it_is_the_story_the_mac_tells() {
    let sample: Value =
        serde_json::from_str(include_str!("../../../../parity/year-story.json")).unwrap();
    let prices: PriceTable = serde_json::from_value(sample["prices"].clone()).unwrap();
    for case in sample["cases"].as_array().unwrap() {
        let zone = case["zone"].as_str().unwrap();
        let calendar = LedgerCalendar::in_zone(zone.parse().unwrap());
        let now: Instant = case["now"].as_str().unwrap().parse().unwrap();
        let mut records: BTreeMap<SpendAgent, Vec<AgentUsageRecord>> = BTreeMap::new();
        for row in sample["records"].as_array().unwrap() {
            let text = |at: usize| row[at].as_str().map(str::to_owned);
            let count = |at: usize| row[at].as_i64().unwrap();
            let agent = match row[1].as_str().unwrap() {
                "claudeCode" => SpendAgent::ClaudeCode,
                "codex" => SpendAgent::Codex,
                _ => SpendAgent::OpenCode,
            };
            records.entry(agent).or_default().push(AgentUsageRecord {
                timestamp: text(0).unwrap().parse().unwrap(),
                model: text(2).unwrap(),
                tally: TokenTally {
                    input: count(3),
                    output: count(4),
                    cache_read: count(5),
                    cache_write: count(6),
                    ..TokenTally::default()
                },
                session_id: text(7),
                project: text(8),
                ..AgentUsageRecord::default()
            });
        }
        let ledgers: Ledgers = records
            .iter()
            .map(|(agent, records)| {
                let origin = LedgerOrigin::ImportedRecords;
                let ledger =
                    pulse_spend::ledger::build(records, &prices, "sample", None, calendar, origin);
                (*agent, Arc::new(ledger))
            })
            .collect();
        let recap =
            Recap::build(RecapPeriod::Year(2026), &ledgers, &prices, now, calendar).unwrap();
        let paid = case["paid"].as_f64();
        let ours = YearStory::build(&recap, &ledgers, paid, "en", now, calendar).unwrap();
        same(&serde_json::to_value(ours).unwrap(), &case["story"], zone);
    }
}

#[test]
fn a_month_is_led_by_any_model_of_the_year() {
    // Seven models; the lightest of the year leads January.
    let mut records: Vec<_> = (1..=6_u32)
        .map(|n| {
            record(
                at(n + 5, 3, 12),
                &format!("m{n}"),
                input(1000 * i64::from(n)),
            )
        })
        .collect();
    records.push(record(at(1, 5, 12), "early", input(900)));
    records.push(record(at(1, 6, 12), "m6", input(10)));
    let ledgers = ledgers_of(&[(SpendAgent::ClaudeCode, records)]);
    let story = story(&ledgers, ended()).unwrap();
    assert_eq!(story.model_count, 7);
    assert_eq!(story.models.len(), LISTED);
    assert!(story.models.iter().all(|model| model.name != "early"));
    assert_eq!(story.leaders.len(), 12);
    assert_eq!(story.leaders[0].as_ref().unwrap().name, "early");
    assert_eq!(story.leaders[1], None);
    assert_eq!(story.leaders[10].as_ref().unwrap().tokens, 6000);
}

#[test]
fn the_lunar_new_year_is_told_only_where_it_is_a_holiday() {
    let eve = |year, language: &str| {
        holidays(year, language)
            .into_iter()
            .find(|day| day.name == HolidayName::LunarNewYearsEve)
            .map(|day| day.at)
    };
    assert_eq!(eve(2026, "zh-Hans"), Some(46));
    assert_eq!(eve(2027, "zh-Hant"), Some(35));
    assert_eq!(eve(2026, "ko"), Some(46));
    assert_eq!(eve(2026, "en"), None);
    let days: Vec<_> = holidays(2028, "en").iter().map(|day| day.at).collect();
    assert_eq!(days, [0, 359]);
    // A quiet holiday is not told.
    let ledgers = claude(&[(at(2, 16, 9), 5), (at(3, 1, 9), 5)]);
    let told = story(&ledgers, ended()).unwrap().holidays;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].at, 46);
}

#[test]
fn what_is_not_known_is_left_out() {
    let ledgers = ledgers_of(&[(
        SpendAgent::ClaudeCode,
        vec![record(at(9, 3, 9), "nobody", input(100))],
    )]);
    let told = serde_json::to_value(story(&ledgers, at(10, 5, 12)).unwrap()).unwrap();
    for name in ["before", "cost", "paid", "saved"] {
        assert!(told.get(name).is_none(), "{name}");
    }
    assert_eq!(told["until"], 278);
    assert_eq!(told["days"].as_array().unwrap().len(), 278);
    assert_eq!(told["leaders"][0], Value::Null);
}

/// The pages fetch the mark of a model or tool by its name.
#[test]
fn every_mark_is_a_picture_the_pages_can_have() {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../Sources/Pulse/Resources"
    );
    for icon in SpendAgent::ALL.iter().filter_map(|agent| agent.icon()) {
        let file = std::path::Path::new(folder).join(format!("{icon}.svg"));
        assert!(file.is_file(), "{icon}");
    }
}

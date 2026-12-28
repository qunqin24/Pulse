//! Swift's `UsageArchiveTests` and `ArchiveOverflowTests`, as far as they are
//! about `AgentArchive`, and what is particular to this port. All made up.
use super::*;
use crate::{AgentUsageRecord, ledger, test_support::price};
use pulse_platform::replay::MemoryStorage;

const BUSY: i64 = 5_000_000_000_000_000_000;

fn calendar() -> LedgerCalendar {
    LedgerCalendar::in_zone(chrono_tz::UTC)
}

fn when() -> Instant {
    Instant::from_timestamp(1_780_000_000, 0).unwrap()
}

fn hours(n: i64) -> Instant {
    when() + chrono::TimeDelta::hours(n)
}

fn prices() -> PriceTable {
    PriceTable::from([
        ("gpt-5".into(), price("GPT-5", [1.25, 10.], None)),
        ("m".into(), price("M", [1., 1.], None)),
    ])
}

fn record(session: &str, id: &str, at: Instant, input: i64) -> AgentUsageRecord {
    AgentUsageRecord {
        timestamp: at,
        model: "gpt-5".into(),
        tally: TokenTally {
            input,
            output: 100,
            ..TokenTally::default()
        },
        session_id: Some(session.into()),
        deduplication_id: Some(id.into()),
        ..AgentUsageRecord::default()
    }
}

fn built(records: &[AgentUsageRecord]) -> UsageLedger {
    ledger::build(
        records,
        &prices(),
        "test",
        None,
        calendar(),
        LedgerOrigin::LocalTranscripts,
    )
}

fn shown(archive: &AgentArchive, live: &UsageLedger) -> UsageLedger {
    archive.merged(live, &prices(), None, calendar())
}

fn ids(ledger: &UsageLedger) -> Vec<&str> {
    let mut ids: Vec<_> = ledger.sessions.iter().map(|s| s.id.as_str()).collect();
    ids.sort_unstable();
    ids
}

fn total(ledger: &UsageLedger) -> i64 {
    ledger.days.iter().map(|day| day.tokens).sum()
}

#[test]
fn a_deleted_session_is_kept_once_and_a_refiled_one_is_not() {
    let first = built(&[
        record("s1", "m1", when(), 1000),
        record("s2", "m2", hours(1), 1000),
    ]);
    let mut archive = AgentArchive::empty(calendar());
    assert!(archive.absorb(&first, None, calendar()));
    assert!(!archive.absorb(&first, None, calendar()));
    assert!(shown(&archive, &first) == first);

    // `s1`'s message is now filed under `s2`: the day is whole, and `s1`'s old
    // row would count it twice.
    let refiled = built(&[
        record("s2", "m1", when(), 1000),
        record("s2", "m2", hours(1), 1000),
    ]);
    archive.absorb(&refiled, Some(&first), calendar());
    let ledger = shown(&archive, &refiled);
    assert_eq!(ledger.days, refiled.days);
    assert_eq!(ids(&ledger), ["test#s2"]);

    // `s1` gone with its work: kept, and shown.
    let mut gone = AgentArchive::empty(calendar());
    gone.absorb(&first, None, calendar());
    let without = built(&[record("s2", "m2", hours(1), 1000)]);
    gone.absorb(&without, Some(&first), calendar());
    let kept = shown(&gone, &without);
    assert_eq!(kept.days, first.days);
    assert_eq!(kept.slots, first.slots);
    assert_eq!(ids(&kept), ["test#s1", "test#s2"]);

    // Back in the store, it is read from there and no longer kept.
    gone.absorb(&first, Some(&without), calendar());
    assert!(gone.sessions.is_empty());
    assert!(shown(&gone, &first) == first);
}

#[test]
fn marks_of_other_readers_stand_only_where_these_see_nothing() {
    let later = hours(48);
    let mut archive = AgentArchive::empty(calendar());
    archive.absorb(
        &built(&[
            record("s1", "m1", when(), 9000),
            record("s3", "m3", later, 1000),
        ]),
        None,
        calendar(),
    );
    archive.readings = READINGS - 1;
    archive.has_partial_counts = true;
    let newer = built(&[record("s3", "m3", later, 10)]);
    // Before a stable read rewrites the archive, what is shown is trimmed too.
    let unsettled = shown(&archive, &newer);
    assert_eq!(total(&unsettled), 9100 + 110);
    assert!(!unsettled.has_partial_counts);
    assert!(archive.absorb(&newer, None, calendar()));
    assert_eq!(archive.readings, READINGS);
    assert_eq!(total(&shown(&archive, &newer)), 9100 + 110);
}

#[test]
fn a_change_of_time_zone_adds_nothing() {
    let mut late = record("s2", "m2", hours(1), 1000);
    late.is_aggregate = true;
    let live = built(&[record("s1", "m1", when(), 1000), late]);
    let mut archive = AgentArchive::empty(calendar());
    archive.absorb(&live, None, calendar());
    assert_eq!(archive.day_rest.len(), 1);
    // As if the marks had been cut half a world away.
    archive.time_zone = "Pacific/Kiritimati".into();
    let ledger = shown(&archive, &live);
    assert_eq!(ledger.days, live.days);
    assert_eq!(ledger.slots, live.slots);
    // With nothing seen on the day or beside it, the day's mark moves to where
    // its noon falls now.
    let moved = shown(&archive, &UsageLedger::empty());
    assert_eq!(total(&moved), total(&live));
}

#[test]
fn aggregate_work_and_work_without_a_split_are_kept_by_day() {
    let mut whole = record("s1", "m1", when(), 1000);
    whole.is_aggregate = true;
    let mut bare = record("s2", "m2", hours(1), 0);
    bare.tally = TokenTally::default();
    bare.unclassified_tokens = 700;
    let mut silent = record("s3", "m3", hours(1), 0);
    silent.model = "unknown-model".into();
    silent.tally = TokenTally::default();
    silent.unclassified_tokens = 5;
    let first = built(&[whole, bare, silent]);
    let mut archive = AgentArchive::empty(calendar());
    archive.absorb(&first, None, calendar());
    archive.absorb(&UsageLedger::empty(), Some(&first), calendar());
    let kept = shown(&archive, &UsageLedger::empty());
    assert_eq!(total(&kept), 1100 + 700 + 5);
    assert_eq!(kept.days[0].model_unclassified_tokens["gpt-5"], 700);
    assert_eq!(kept.days[0].unpriced_tokens, 705);
    assert_eq!(kept.unpriced_models, ["unknown-model"]);
    assert!(kept.has_aggregate_timing);
    // Only the work with a quarter-hour is in one.
    assert_eq!(kept.slots.iter().map(|s| s.tokens).sum::<i64>(), 705);
    assert_eq!(ids(&kept), ["test#s1", "test#s2", "test#s3"]);
}

#[test]
fn the_file_is_the_mac_s() {
    let storage = MemoryStorage::default();
    // As the Mac writes it: a date in seconds since 2001, zero counts left out.
    let mac = r#"{"format":1,"readings":17,"timeZone":"GMT","slots":{"1977777":{"gpt-5":{"input":10,"output":2,"contextBands":{"128000":{"input":10}}}}},"slotExtra":{},"dayRest":{},"dayUnclassified":{"2026-05-28":{"m":4}},"hasAggregateTiming":false,"hasPartialCounts":false,"origin":"localTranscripts","sessions":{"test#s":{"id":"test#s","name":"s","project":{"identity":{"label":{"_0":"api"}},"name":"api"},"start":801692800,"end":801692800,"tokens":12,"cost":0.5,"unpricedTokens":0,"slots":[{"start":801692100,"tokens":12,"cost":0.5,"unpricedTokens":0,"models":{},"modelCosts":{}}],"days":[]}}}"#;
    storage.save(&AgentArchive::file(SpendAgent::WorkBuddy), Some(mac.into()));
    let archive = AgentArchive::load(&storage, SpendAgent::WorkBuddy, calendar()).unwrap();
    assert_eq!(
        archive.slots["1977777"]["gpt-5"].context_bands[&128_000].input,
        10
    );
    assert_eq!(archive.sessions["test#s"].tokens, 12);
    assert!(archive.save(&storage, SpendAgent::WorkBuddy));
    let written = storage
        .load(&AgentArchive::file(SpendAgent::WorkBuddy))
        .unwrap();
    let again: Value = serde_json::from_slice(&written).unwrap();
    for key in [
        "format",
        "readings",
        "timeZone",
        "slots",
        "slotExtra",
        "dayRest",
        "dayUnclassified",
        "hasAggregateTiming",
        "hasPartialCounts",
        "origin",
        "sessions",
    ] {
        assert!(again.get(key).is_some(), "{key}");
    }
    assert_eq!(
        AgentArchive::load(&storage, SpendAgent::WorkBuddy, calendar()),
        Some(archive)
    );
    assert_eq!(
        AgentArchive::file(SpendAgent::KiloCli),
        "archive-agent-kiloCLI.json"
    );
}

#[test]
fn an_archive_that_cannot_be_read_is_not_an_empty_one() {
    let storage = MemoryStorage::default();
    let load = |storage: &MemoryStorage| AgentArchive::load(storage, SpendAgent::Qwen, calendar());
    assert_eq!(load(&storage), Some(AgentArchive::empty(calendar())));
    for broken in ["", "{", "[]", "null", r#"{"format":2}"#, r#"{"slots":7}"#] {
        storage.save(&AgentArchive::file(SpendAgent::Qwen), Some(broken.into()));
        assert_eq!(load(&storage), None, "{broken}");
    }
    // Fields a later build of the same format has not yet added read as empty.
    storage.save(&AgentArchive::file(SpendAgent::Qwen), Some("{}".into()));
    assert_eq!(load(&storage), Some(AgentArchive::empty(calendar())));

    /// There, and held by somebody else.
    struct Held;
    impl Storage for Held {
        fn load(&self, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn save(&self, _: &str, _: Option<Vec<u8>>) -> bool {
            false
        }
        fn metadata(&self, _: &str) -> Option<(u64, Instant)> {
            Some((9, when()))
        }
    }
    assert_eq!(
        AgentArchive::load(&Held, SpendAgent::Qwen, calendar()),
        None
    );
}

#[test]
fn version_17_preserves_mixed_days_for_agents_whose_rows_did_not_change() {
    let storage = MemoryStorage::default();
    let mut archive = AgentArchive::empty(calendar());
    archive.readings = 16;
    for (agent, readings) in [(SpendAgent::WorkBuddy, 17), (SpendAgent::Grok, 16)] {
        assert!(archive.save(&storage, agent));
        let loaded = AgentArchive::load(&storage, agent, calendar()).unwrap();
        assert_eq!(loaded.readings, readings);
    }
}

#[test]
fn the_readers_answer_to_the_mac_s_number() {
    let swift =
        include_str!("../../../../Sources/Pulse/Usage/AgentCache.swift").replace("\r\n", "\n");
    assert!(swift.contains(&format!("static let version = {READINGS}\n")));
}

#[test]
fn devin_desktop_is_read_without_an_archive() {
    assert!(!AgentArchive::keeps(SpendAgent::DevinDesktop));
    assert!(AgentArchive::keeps(SpendAgent::DevinCli));
}

fn input(input: i64) -> TokenTally {
    TokenTally {
        input,
        ..TokenTally::default()
    }
}

#[test]
fn merging_clamps_day_and_room_additions_that_would_overflow() {
    let mut archive = AgentArchive::empty(calendar());
    archive.slots = BTreeMap::from([(
        slot_key(when()),
        BTreeMap::from([("m".into(), input(i64::MAX))]),
    )]);
    archive.day_unclassified = BTreeMap::from([(
        day_key(when(), calendar()),
        BTreeMap::from([("u".into(), 5)]),
    )]);
    let merged = archive.merged(&UsageLedger::empty(), &PriceTable::new(), None, calendar());
    assert_eq!(merged.days.len(), 1);
    assert_eq!(merged.days[0].tokens, i64::MAX);
    assert_eq!(merged.days[0].unpriced_tokens, i64::MAX);
    assert_eq!(
        merged.days[0].models,
        BTreeMap::from([("m".into(), i64::MAX)])
    );
    assert!(merged.has_partial_counts);
    assert!(merged.slots.is_empty());
}

#[test]
fn merging_keeps_the_partial_flag_of_an_overflowing_pricing_pass() {
    let start = calendar().start_of_day(when()) + chrono::TimeDelta::hours(10);
    let mut archive = AgentArchive::empty(calendar());
    for at in [start, start + chrono::TimeDelta::minutes(15)] {
        archive
            .slots
            .insert(slot_key(at), BTreeMap::from([("m".into(), input(BUSY))]));
    }
    let merged = archive.merged(&UsageLedger::empty(), &prices(), None, calendar());
    assert!(merged.has_partial_counts);
    assert_eq!(merged.days[0].tokens, BUSY);
    assert!(merged.slots.iter().all(|slot| slot.tokens >= 0));
}

#[test]
fn marks_tolerate_sums_that_overflow_across_models_and_slots() {
    let start = calendar().start_of_day(when());
    let mut slot = LedgerSlot::new(when(), i64::MAX, 0.0);
    slot.unpriced_tokens = i64::MAX;
    slot.models = BTreeMap::from([("a".into(), input(BUSY)), ("b".into(), input(BUSY))]);
    let mut day = LedgerDay::new(
        start,
        i64::MAX,
        0.0,
        i64::MAX,
        BTreeMap::from([("a".into(), BUSY), ("b".into(), BUSY)]),
    );
    day.tally = input(i64::MAX);
    day.model_tallies = slot.models.clone();
    let mut ledger = UsageLedger::empty();
    ledger.days = vec![day];
    ledger.earliest = Some(start);
    ledger.unpriced_models = vec!["a".into(), "b".into()];
    ledger.slots = vec![slot];
    let mut archive = AgentArchive::empty(calendar());
    assert!(archive.absorb(&ledger, None, calendar()));
    let merged = archive.merged(&ledger, &PriceTable::new(), None, calendar());
    assert_eq!(merged.days, ledger.days);
    assert_eq!(merged.slots, ledger.slots);

    // Two entries for one quarter-hour add up past the most there is.
    let bare = LedgerSlot::new(when(), i64::MAX, 0.0);
    let mut ledger = UsageLedger::empty();
    ledger.slots = vec![bare.clone(), bare];
    let mut archive = AgentArchive::empty(calendar());
    assert!(archive.absorb(&ledger, None, calendar()));
    assert_eq!(archive.slot_extra[&slot_key(when())], i64::MAX);

    let more = beyond(&input(i64::MAX), &input(-1));
    assert_eq!((more.input, more.total()), (i64::MAX, i64::MAX));
}

#[test]
fn kept_sessions_fold_repeated_days_and_slots_without_overflowing() {
    let start = calendar().start_of_day(when());
    let base = LedgerSession {
        id: "s".into(),
        name: "s".into(),
        title: None,
        is_review: false,
        project: None,
        start: start + chrono::TimeDelta::hours(1),
        end: start + chrono::TimeDelta::hours(2),
        tokens: BUSY,
        cost: 0.0,
        unpriced_tokens: BUSY,
        slots: Vec::new(),
        days: Vec::new(),
    };
    let mut by_days = base.clone();
    by_days.days = vec![
        pulse_engine::usage_ledger::SessionDay {
            date: start,
            tokens: BUSY,
            cost: 0.0,
            unpriced_tokens: 0,
        };
        2
    ];
    let mut by_slots = base.clone();
    by_slots.slots = vec![LedgerSlot::new(base.start, BUSY, 0.0); 2];
    for session in [by_days, by_slots] {
        let mut archive = AgentArchive::empty(calendar());
        archive.day_unclassified = BTreeMap::from([(
            day_key(start, calendar()),
            BTreeMap::from([("u".into(), i64::MAX)]),
        )]);
        archive.sessions = BTreeMap::from([("s".into(), session)]);
        let merged = archive.merged(&UsageLedger::empty(), &PriceTable::new(), None, calendar());
        assert!(merged.sessions.is_empty());
        assert_eq!(merged.days[0].tokens, i64::MAX);
    }
}

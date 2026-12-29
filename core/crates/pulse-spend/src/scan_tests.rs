//! The parts of Swift's `AgentCacheTests` and `KeptSpendScanTests` that apply.
use super::*;
use crate::test_support::{now, price};
use pulse_platform::{
    Storage,
    replay::{FixedPaths, MemoryFiles, offline},
};
use std::{cell::RefCell, collections::BTreeMap};

const HOME: &str = "/home/me";
const LOG: &str = "/home/me/.qwen/projects/-work-api/chats/a.jsonl";

fn line(id: &str, tokens: i64) -> String {
    format!(
        r#"{{"uuid":"{id}","type":"assistant","sessionId":"s","timestamp":"2026-09-14T08:00:00Z","model":"qwen3-coder","cwd":"/work/api","usageMetadata":{{"promptTokenCount":{tokens},"candidatesTokenCount":0,"totalTokenCount":{tokens}}}}}"#
    )
}

fn holding(files: &[(&str, &str)]) -> Env {
    let mut env = offline(HOME.into(), now());
    env.paths = Arc::new(FixedPaths {
        home: HOME.into(),
        data: "/data".into(),
        configs: BTreeMap::new(),
    });
    put(&mut env, files);
    env
}

fn put(env: &mut Env, files: &[(&str, &str)]) {
    env.files = Arc::new(MemoryFiles(
        files
            .iter()
            .map(|(path, text)| (PathBuf::from(path), (text.as_bytes().to_vec(), now())))
            .collect(),
    ));
}

fn run(env: &Env, kept: &mut Kept, prices: &PriceTable, afresh: bool) -> Scanned {
    let readers = Readers::default();
    scan(
        env,
        &Environment::new(),
        &readers,
        kept,
        prices,
        afresh,
        &|_| true,
    )
    .unwrap()
}

fn tokens(scanned: &Scanned) -> i64 {
    scanned.ledgers[&SpendAgent::Qwen].all_time().0
}

#[test]
fn only_agents_with_records_are_read_and_each_is_announced() {
    let env = holding(&[(LOG, &line("a", 100))]);
    let told = RefCell::new(Vec::new());
    let scanned = scan(
        &env,
        &Environment::new(),
        &Readers::default(),
        &mut Kept::default(),
        &PriceTable::new(),
        false,
        &|step| {
            told.borrow_mut().extend(step);
            true
        },
    )
    .unwrap();
    assert_eq!(tokens(&scanned), 100);
    assert_eq!(scanned.ledgers.len(), 1);
    let step = Progress {
        agent: SpendAgent::Qwen,
        index: 0,
        total: 1,
    };
    assert_eq!(told.into_inner(), [step]);
}

#[test]
fn a_store_is_read_again_only_when_it_or_a_price_changed() {
    let mut env = holding(&[(LOG, &line("a", 100))]);
    let none = PriceTable::new();
    let mut kept = Kept::default();
    let first = run(&env, &mut kept, &none, false);
    let again = run(&env, &mut kept, &none, false);
    let same = |a: &Scanned, b: &Scanned| {
        Arc::ptr_eq(&a.ledgers[&SpendAgent::Qwen], &b.ledgers[&SpendAgent::Qwen])
    };
    assert!(same(&first, &again));
    assert!(!same(&again, &run(&env, &mut kept, &none, true)));

    // Another start of Pulse finds the ledger in the file.
    let saved = env.storage.load("spend-qwen.json").unwrap();
    let mut changed: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    changed["ledger"]["days"][0]["tokens"] = 7.into();
    let marked = serde_json::to_vec(&changed).unwrap();
    env.storage.save("spend-qwen.json", Some(marked));
    assert_eq!(tokens(&run(&env, &mut Kept::default(), &none, false)), 7);

    // A price that arrives later applies to what was kept without one.
    let prices = PriceTable::from([("qwen3-coder".into(), price("Qwen3 Coder", [1., 1.], None))]);
    let priced = run(&env, &mut kept, &prices, false);
    assert!(priced.ledgers[&SpendAgent::Qwen].all_time().1 > 0.);

    // More was written to the log.
    let more = [line("a", 100), line("b", 11)].join("\n");
    put(&mut env, &[(LOG, &more)]);
    assert_eq!(tokens(&run(&env, &mut kept, &none, false)), 111);
}

#[test]
fn a_scan_that_is_stopped_gives_and_keeps_nothing() {
    let env = holding(&[(LOG, &line("a", 100))]);
    for stops_while_reading in [false, true] {
        let mut kept = Kept::default();
        let scanned = scan(
            &env,
            &Environment::new(),
            &Readers::default(),
            &mut kept,
            &PriceTable::new(),
            false,
            &|step| stops_while_reading && step.is_some(),
        );
        assert!(scanned.is_none() && kept.0.is_empty());
        assert!(env.storage.load("spend-qwen.json").is_none());
    }
}

#[test]
fn a_database_s_log_is_part_of_its_store_and_its_index_is_not() {
    let base = "/home/me/.local/share/opencode/opencode.db";
    let print = |files: &[(&str, &str)]| {
        let env = holding(files);
        source_fingerprint(&env, SpendAgent::OpenCode, &[base.into()])
    };
    let wal = format!("{base}-wal");
    let shm = format!("{base}-shm");
    let alone = print(&[(base, "db")]);
    assert_ne!(alone, print(&[(base, "db"), (&wal, "x")]));
    assert_eq!(alone, print(&[(base, "db"), (&shm, "x")]));
}

#[test]
fn devin_desktop_needs_evidence_of_its_own() {
    let database = "/home/me/.local/share/devin/cli/sessions.db";
    let present = SpendAgent::present(&holding(&[(database, "db")]), &Environment::new());
    assert_eq!(present, [SpendAgent::DevinCli]);
}

const BUDDY: &str = "/home/me/.workbuddy/projects";
const KEPT: &str = "archive-agent-workBuddy.json";
const LAST: &str = "spend-workBuddy.json";

fn buddy(id: &str, session: &str, day: i64, input: i64) -> String {
    let at = 1_780_000_000_000 + 86_400_000 * day;
    format!(
        r#"{{"id":"{id}","type":"message","role":"assistant","timestamp":{at},"sessionId":"{session}","message":{{"model":"gpt-5","usage":{{"input_tokens":{input},"output_tokens":200}}}}}}"#
    )
}

/// `s1` written twice, a copy of its file in another folder of the store, and
/// `s2` three days later.
fn store(parts: &[&str]) -> Vec<(String, String)> {
    let all = [
        ("a/s1.jsonl", buddy("m1", "s1", 0, 1000)),
        ("b/s1.jsonl", buddy("m1", "s1", 0, 1000)),
        ("a/s2.jsonl", buddy("m2", "s2", 3, 400)),
    ];
    all.into_iter()
        .filter(|(name, _)| parts.contains(name))
        .map(|(name, text)| (format!("{BUDDY}/{name}"), text))
        .collect()
}

const WHOLE: [&str; 3] = ["a/s1.jsonl", "b/s1.jsonl", "a/s2.jsonl"];

fn holding_store(parts: &[&str]) -> Env {
    let mut env = holding(&[]);
    put_store(&mut env, parts);
    env
}

fn put_store(env: &mut Env, parts: &[&str]) {
    let files = store(parts);
    let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (&a[..], &b[..])).collect();
    put(env, &files);
}

fn priced_table() -> PriceTable {
    PriceTable::from([("gpt-5".into(), price("GPT-5", [1.25, 10.], None))])
}

fn work(env: &Env, kept: &mut Kept) -> Arc<UsageLedger> {
    run(env, kept, &priced_table(), false).ledgers[&SpendAgent::WorkBuddy].clone()
}

#[test]
fn a_store_that_deletes_a_session_keeps_its_day_money_hours_and_row() {
    let mut env = holding_store(&WHOLE);
    let mut kept = Kept::default();
    let before = work(&env, &mut kept);
    assert_eq!(before.all_time().0, 1200 + 600);
    assert!(before.all_time().1 > 0.);

    // One copy gone: nothing was lost, so nothing is added.
    put_store(&mut env, &["b/s1.jsonl", "a/s2.jsonl"]);
    assert_eq!(work(&env, &mut kept).days, before.days);

    // Both gone: the day is kept, priced, in its quarter-hour, with its row.
    put_store(&mut env, &["a/s2.jsonl"]);
    let deleted = work(&env, &mut kept);
    assert_eq!(deleted.days, before.days);
    assert_eq!(deleted.slots, before.slots);
    assert_eq!(deleted.sessions, before.sessions);
    assert_eq!(deleted.earliest, before.earliest);

    // Read again by another start of Pulse, from the two files alone, and by
    // the card, which counts the store the same way.
    assert_eq!(work(&env, &mut Kept::default()).days, before.days);
    let card = agent(
        &env,
        &Environment::new(),
        &Readers::default(),
        SpendAgent::WorkBuddy,
        &priced_table(),
    );
    assert_eq!(card.days, before.days);
    // Rescan reads the store again and shows the same.
    let again = run(&env, &mut kept, &priced_table(), true);
    assert_eq!(again.ledgers[&SpendAgent::WorkBuddy].days, before.days);
    // What is saved of the last read is the store's alone.
    let saved: Saved = serde_json::from_slice(&env.storage.load(LAST).unwrap()).unwrap();
    assert_eq!(saved.ledger.all_time().0, 600);
}

#[test]
fn what_was_deleted_while_pulse_was_not_running_is_taken_from_the_last_read() {
    let mut env = holding_store(&WHOLE);
    let before = work(&env, &mut Kept::default());
    // As left by a build that kept no history.
    env.storage.save(KEPT, None);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&env.storage.load(LAST).unwrap()).unwrap();
    saved["stamp"]["version"] = UNNUMBERED.into();
    env.storage
        .save(LAST, Some(serde_json::to_vec(&saved).unwrap()));
    put_store(&mut env, &["a/s2.jsonl"]);
    let after = work(&env, &mut Kept::default());
    assert_eq!(after.days, before.days);
    assert_eq!(after.sessions, before.sessions);
}

#[test]
fn a_last_read_cut_in_another_time_zone_adds_nothing() {
    let mut env = holding_store(&WHOLE);
    let before = work(&env, &mut Kept::default());
    let mut saved: serde_json::Value =
        serde_json::from_slice(&env.storage.load(LAST).unwrap()).unwrap();
    saved["stamp"]["zone"] = "Pacific/Kiritimati".into();
    // Its days would fall on other ones here.
    for day in saved["ledger"]["days"].as_array_mut().unwrap() {
        day["date"] = (day["date"].as_f64().unwrap() - 50_000.0).into();
    }
    env.storage
        .save(LAST, Some(serde_json::to_vec(&saved).unwrap()));
    env.storage.save(KEPT, None);
    put_store(&mut env, &["a/s1.jsonl", "a/s2.jsonl"]);
    assert_eq!(work(&env, &mut Kept::default()).days, before.days);
}

#[test]
fn an_archive_that_cannot_be_read_is_left_as_it_is_with_the_last_read() {
    for broken in ["not json", r#"{"format":2,"slots":{}}"#] {
        let mut env = holding_store(&WHOLE);
        let before = work(&env, &mut Kept::default());
        env.storage.save(KEPT, Some(broken.into()));
        let last = env.storage.load(LAST);
        put_store(&mut env, &["a/s2.jsonl"]);
        let mut kept = Kept::default();
        assert_eq!(work(&env, &mut kept).all_time().0, 600, "{broken}");
        assert_eq!(env.storage.load(KEPT), Some(broken.into()));
        assert_eq!(env.storage.load(LAST), last);
        assert!(kept.0.is_empty());
        // Once it reads again, the last read still raises the marks.
        env.storage.save(KEPT, None);
        assert_eq!(work(&env, &mut kept).days, before.days);
    }
}

/// Refuses to write the kept history.
struct Full(Arc<dyn Storage>);
impl Storage for Full {
    fn load(&self, name: &str) -> Option<Vec<u8>> {
        self.0.load(name)
    }
    fn save(&self, name: &str, bytes: Option<Vec<u8>>) -> bool {
        !name.starts_with("archive-") && self.0.save(name, bytes)
    }
}

#[test]
fn the_last_read_is_replaced_only_after_the_history_is_written() {
    let mut env = holding_store(&WHOLE);
    let before = work(&env, &mut Kept::default());
    let disk = env.storage.clone();
    let history = disk.load(KEPT);
    let last = disk.load(LAST);
    env.storage = Arc::new(Full(disk.clone()));
    // A new session must be marked, and cannot be.
    let mut files = store(&["a/s2.jsonl"]);
    files.push((format!("{BUDDY}/a/s3.jsonl"), buddy("m3", "s3", 5, 100)));
    let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (&a[..], &b[..])).collect();
    put(&mut env, &files);
    let shown = work(&env, &mut Kept::default());
    assert_eq!(shown.all_time().0, before.all_time().0 + 300);
    assert_eq!(disk.load(KEPT), history);
    assert_eq!(disk.load(LAST), last);

    env.storage = disk;
    assert_eq!(work(&env, &mut Kept::default()).sessions.len(), 3);
    assert_ne!(env.storage.load(LAST), last);
}

#[test]
fn a_read_that_is_not_stable_shows_the_history_and_changes_none_of_it() {
    let mut env = holding_store(&WHOLE);
    let before = work(&env, &mut Kept::default());
    let history = env.storage.load(KEPT);
    let readers = Readers::default();
    let prices = priced_table();
    let (merged, safe) = keep(
        &env,
        &readers,
        SpendAgent::WorkBuddy,
        UsageLedger::empty(),
        Some(&before),
        false,
        &prices,
        &|| true,
    )
    .unwrap();
    assert!(safe);
    assert_eq!(merged.days, before.days);
    assert_eq!(env.storage.load(KEPT), history);
    // Devin Desktop has no history to show or to write.
    put_store(&mut env, &[]);
    let (merged, _) = keep(
        &env,
        &readers,
        SpendAgent::DevinDesktop,
        (*before).clone(),
        None,
        true,
        &prices,
        &|| true,
    )
    .unwrap();
    assert!(merged == *before);
    assert!(
        env.storage
            .load("archive-agent-devinDesktop.json")
            .is_none()
    );
}

#[test]
fn a_scan_stopped_after_reading_writes_neither_the_history_nor_the_last_read() {
    let env = holding_store(&WHOLE);
    let mut kept = Kept::default();
    // Token spend switched off while the store was being read.
    let scanned = scan(
        &env,
        &Environment::new(),
        &Readers::default(),
        &mut kept,
        &priced_table(),
        false,
        &|step| step.is_some(),
    );
    assert!(scanned.is_none() && kept.0.is_empty());
    assert!(env.storage.load(KEPT).is_none() && env.storage.load(LAST).is_none());
}

#[test]
fn a_slice_holds_only_what_an_agent_recorded_for_one_provider() {
    let message = |id: &str, provider: &str, input: i64| {
        format!(
            r#"{{"type":"message","id":"{id}","timestamp":"2026-09-13T10:00:00Z","message":{{"role":"assistant","provider":"{provider}","model":"m","usage":{{"input":{input}}}}}}}"#
        )
    };
    let text = [
        r#"{"type":"session","id":"s"}"#.to_owned(),
        message("a", "stencil", 100),
        message("b", "devin", 7),
    ]
    .join("\n");
    let path = format!("{HOME}/.omp/agent/sessions/p/s.jsonl");
    let env = holding(&[(&path, &text)]);
    let read = |provider: &str| {
        slice(
            &env,
            &Environment::new(),
            SpendAgent::Omp,
            provider,
            &PriceTable::new(),
        )
        .all_time()
        .0
    };
    assert_eq!(read("stencil"), 100);
    assert_eq!(read("devin"), 7);
    assert_eq!(read("nobody"), 0);
}

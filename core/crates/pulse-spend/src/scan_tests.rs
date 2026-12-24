//! The parts of Swift's `AgentCacheTests` and `KeptSpendScanTests` that apply.
use super::*;
use crate::test_support::{now, price};
use pulse_platform::replay::{FixedPaths, MemoryFiles, offline};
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

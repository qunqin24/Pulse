//! Reading every agent this computer has records of, one after the other:
//! Swift's `AgentLedgers.swift` and `AgentCache.swift`. Takes as long as the
//! records are large, so it belongs on a thread that may be kept waiting.
//!
//! Not here yet: Swift's `AgentArchive`, which keeps the counts of records an
//! agent has deleted since. Claude Code's and Codex's are kept, by their reader.
use crate::{
    Environment, Ledgers, SpendAgent, ledger, read_for_ledger,
    stores::{self, OpenCodeIndex, Pricing},
    support,
};
use pulse_engine::{
    PriceTable,
    usage_ledger::{LedgerCalendar, LedgerOrigin, UsageLedger, UsageLedgerReader},
};
use pulse_platform::Env;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

/// What the readers remember between reads, so there is one of each. Shared
/// with whoever else reads the same records.
#[derive(Default)]
pub struct Readers {
    pub transcripts: Mutex<Option<UsageLedgerReader>>,
    pub open_code: Mutex<OpenCodeIndex>,
    pub kilo: Mutex<OpenCodeIndex>,
}

/// Raise when a reader counts the same records differently.
const VERSION: u32 = 1;

/// What a saved ledger was made from. The same stamp is the same ledger.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Stamp {
    version: u32,
    source: String,
    prices: String,
    zone: String,
}

#[derive(Serialize)]
struct Saving<'a> {
    stamp: &'a Stamp,
    ledger: &'a UsageLedger,
}

#[derive(Deserialize)]
struct Saved {
    stamp: Stamp,
    ledger: UsageLedger,
}

/// The ledgers of the last scan, which the next one uses where nothing changed.
#[derive(Default)]
pub struct Kept(BTreeMap<SpendAgent, (Stamp, Arc<UsageLedger>)>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub agent: SpendAgent,
    /// From 0.
    pub index: usize,
    pub total: usize,
}

#[derive(Clone, Default)]
pub struct Scanned {
    pub ledgers: Ledgers,
    /// The agents some of whose records could not be read.
    pub incomplete: BTreeSet<SpendAgent>,
}

fn file(agent: SpendAgent) -> String {
    format!("spend-{}.json", agent.id())
}

fn price_fingerprint(prices: &PriceTable) -> String {
    let ordered: BTreeMap<_, _> = prices.iter().collect();
    serde_json::to_vec(&ordered).map_or_else(|_| String::new(), |bytes| support::digest(&bytes))
}

/// Every file of the store with its size and time, in order.
fn source_fingerprint(env: &Env, agent: SpendAgent, stores: &[PathBuf]) -> String {
    let files = env.files.as_ref();
    // Tencent's tools keep their programs beside their records.
    let exclude: &[&str] = match agent {
        SpendAgent::CodeBuddy | SpendAgent::WorkBuddy => &["binaries"],
        _ => &[],
    };
    let mut lines = Vec::new();
    let mut line = |path: &Path| {
        if let (Some(size), Some(at)) = (files.length(path), files.modified(path)) {
            lines.push(format!(
                "{}\t{size}\t{}.{:09}",
                path.display(),
                at.timestamp(),
                at.timestamp_subsec_nanos()
            ));
        }
    };
    for store in stores {
        if files.is_file(store) {
            line(store);
            // Where SQLite keeps what it has not folded in yet.
            for suffix in ["-wal", "-journal"] {
                let mut beside = store.clone().into_os_string();
                beside.push(suffix);
                line(Path::new(&beside));
            }
        } else {
            for path in support::files(files, std::slice::from_ref(store), &[], &[], exclude) {
                line(&path);
            }
        }
    }
    lines.extend(
        stores
            .iter()
            .map(|root| format!("root\t{}", root.display())),
    );
    lines.sort_unstable();
    support::digest(lines.join("\n").as_bytes())
}

/// Claude Code's or Codex's transcripts. The reader keeps what it has parsed
/// and looks at each file's stamp again.
pub fn transcripts(
    env: &Env,
    readers: &Readers,
    provider: pulse_model::ProviderId,
    prices: &PriceTable,
) -> (UsageLedger, bool) {
    let mut held = readers
        .transcripts
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let reader = held.get_or_insert_with(|| UsageLedgerReader::from_env(env));
    reader.calendar = LedgerCalendar::from_clock(env.clock.as_ref());
    let ledger = reader.ledger_in_env(env, provider, true, prices);
    let incomplete = !reader.notes(provider).is_empty();
    (ledger, incomplete)
}

fn read(
    env: &Env,
    agent: SpendAgent,
    stores: &[PathBuf],
    readers: &Readers,
    prices: &PriceTable,
) -> (UsageLedger, bool) {
    let calendar = LedgerCalendar::from_clock(env.clock.as_ref());
    let pricing = Pricing { prices, calendar };
    let files = env.files.as_ref();
    let Some(first) = stores.first() else {
        return (UsageLedger::empty(), false);
    };
    let indexed = |index: &Mutex<OpenCodeIndex>| {
        let mut index = index.lock().unwrap_or_else(PoisonError::into_inner);
        stores::open_code(files, first, &pricing, agent.price_vendor(), &mut index)
    };
    let whole = |ledger: UsageLedger| (ledger, false);
    match agent {
        SpendAgent::OpenCode => whole(indexed(&readers.open_code)),
        SpendAgent::KiloCli => whole(indexed(&readers.kilo)),
        SpendAgent::Grok => whole(stores::grok(files, first, &pricing)),
        SpendAgent::KimiCli => whole(stores::kimi(files, stores, &pricing)),
        SpendAgent::DevinCli => whole(stores::devin_cli(first, &pricing)),
        _ => {
            let read = read_for_ledger(env, agent.source(), stores);
            let origin = if agent.requires_usage_export() && !read.reads_own_log {
                LedgerOrigin::ImportedRecords
            } else {
                LedgerOrigin::LocalTranscripts
            };
            let ledger = ledger::build(
                &read.records,
                prices,
                agent.id(),
                agent.price_vendor(),
                calendar,
                origin,
            );
            // A source without any counters has nothing to be a part of.
            (
                ledger,
                agent.reports_token_counts() && !read.notes.is_empty(),
            )
        }
    }
}

/// None once `goes_on` says no. It is told each agent before it is read.
/// `afresh` reads every store again, whatever is kept.
pub fn scan(
    env: &Env,
    vars: &Environment,
    readers: &Readers,
    kept: &mut Kept,
    prices: &PriceTable,
    afresh: bool,
    goes_on: &dyn Fn(Option<Progress>) -> bool,
) -> Option<Scanned> {
    let zone = LedgerCalendar::from_clock(env.clock.as_ref())
        .tz()
        .map_or_else(String::new, |zone| zone.name().to_owned());
    let rates = price_fingerprint(prices);
    let present = SpendAgent::present(env, vars);
    let mut scanned = Scanned::default();
    for (index, &agent) in present.iter().enumerate() {
        let step = Progress {
            agent,
            index,
            total: present.len(),
        };
        if !goes_on(Some(step)) {
            return None;
        }
        if let Some(provider) = agent.provider() {
            let (ledger, incomplete) = transcripts(env, readers, provider, prices);
            scanned.ledgers.insert(agent, Arc::new(ledger));
            if incomplete {
                scanned.incomplete.insert(agent);
            }
            continue;
        }
        let stores = agent.stores(env, vars);
        let stamp = || Stamp {
            version: VERSION,
            source: source_fingerprint(env, agent, &stores),
            prices: rates.clone(),
            zone: zone.clone(),
        };
        let before = stamp();
        if !afresh {
            let held = kept
                .0
                .get(&agent)
                .filter(|(stamp, _)| *stamp == before)
                .map(|(_, ledger)| ledger.clone())
                .or_else(|| {
                    let bytes = env.storage.load(&file(agent))?;
                    let saved: Saved = serde_json::from_slice(&bytes).ok()?;
                    (saved.stamp == before).then(|| Arc::new(saved.ledger))
                });
            if let Some(ledger) = held {
                kept.0.insert(agent, (before, ledger.clone()));
                scanned.ledgers.insert(agent, ledger);
                continue;
            }
        }
        if afresh {
            let forgotten = match agent {
                SpendAgent::OpenCode => Some(&readers.open_code),
                SpendAgent::KiloCli => Some(&readers.kilo),
                _ => None,
            };
            if let Some(index) = forgotten {
                *index.lock().unwrap_or_else(PoisonError::into_inner) = OpenCodeIndex::default();
            }
        }
        let (ledger, incomplete) = read(env, agent, &stores, readers, prices);
        if !goes_on(None) {
            return None;
        }
        let ledger = Arc::new(ledger);
        if incomplete {
            scanned.incomplete.insert(agent);
        }
        // Kept only when it is whole and the store held still meanwhile.
        if !incomplete && stamp() == before {
            let saving = Saving {
                stamp: &before,
                ledger: &ledger,
            };
            if let Ok(bytes) = serde_json::to_vec(&saving) {
                env.storage.save(&file(agent), Some(bytes));
            }
            kept.0.insert(agent, (before, ledger.clone()));
        } else {
            kept.0.remove(&agent);
        }
        scanned.ledgers.insert(agent, ledger);
    }
    kept.0
        .retain(|agent, _| scanned.ledgers.contains_key(agent));
    Some(scanned)
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;

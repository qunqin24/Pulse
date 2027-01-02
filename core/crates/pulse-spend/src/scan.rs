//! Reading every agent this computer has records of, one after the other:
//! Swift's `AgentLedgers.swift` and `AgentCache.swift`. Takes as long as the
//! records are large, so it belongs on a thread that may be kept waiting.
//!
//! The counts of records an agent has deleted since are kept too: Claude
//! Code's and Codex's by their reader, the others' in `archive.rs`.
use crate::{
    Environment, Ledgers, SpendAgent,
    archive::{AgentArchive, READINGS},
    ledger, read_for_ledger,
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
    /// Held while an agent's kept history is raised and written.
    archive: Mutex<()>,
}

/// What a saved ledger is stamped with: `READINGS`, which says how to raise it.
const VERSION: u32 = READINGS as u32;
/// 2: a gateway's `route/model` falls back to the model's own rate (#152).
const PRICE_RULES: u32 = 2;
/// Builds before the history was kept stamped their ledgers with this, over
/// the same readers.
const UNNUMBERED: u32 = 1;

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
pub struct Kept(BTreeMap<SpendAgent, (Stamp, ArchiveStamp, Arc<UsageLedger>)>);

/// The size and time of an agent's kept history, which another reader of the
/// same store may have raised.
type ArchiveStamp = Option<(u64, pulse_engine::Instant)>;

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

/// The price table, and the rules that look a model up in it: money kept under
/// older rules is out of date though the table is the same.
fn price_fingerprint(prices: &PriceTable) -> String {
    let ordered: BTreeMap<_, _> = prices.iter().collect();
    serde_json::to_vec(&(PRICE_RULES, ordered))
        .map_or_else(|_| String::new(), |bytes| support::digest(&bytes))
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

/// The live ledger with the agent's kept history added in, after a stable
/// read has raised the marks. False beside it when the history could not be
/// read or written: what was kept of the last read then stays as it is, to
/// raise the marks another time. None once `goes_on` says no.
#[allow(clippy::too_many_arguments)]
fn keep(
    env: &Env,
    readers: &Readers,
    agent: SpendAgent,
    live: UsageLedger,
    previous: Option<&UsageLedger>,
    stable: bool,
    prices: &PriceTable,
    goes_on: &dyn Fn() -> bool,
) -> Option<(UsageLedger, bool)> {
    let calendar = LedgerCalendar::from_clock(env.clock.as_ref());
    let _one_at_a_time = readers
        .archive
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if !goes_on() {
        return None;
    }
    if !AgentArchive::keeps(agent) {
        return Some((live, true));
    }
    let storage = env.storage.as_ref();
    let Some(mut archive) = AgentArchive::load(storage, agent, calendar) else {
        return Some((live, false));
    };
    let mut safe = true;
    if stable && archive.absorb(&live, previous, calendar) {
        safe = archive.save(storage, agent);
    }
    let merged = archive.merged(&live, prices, agent.price_vendor(), calendar);
    Some((merged, safe))
}

/// What an agent's records come to, and whether some could not be read.
struct One {
    ledger: Arc<UsageLedger>,
    incomplete: bool,
}

/// One agent other than the two with transcripts. None once `goes_on` says no,
/// and then nothing has been written.
#[allow(clippy::too_many_arguments)]
fn one(
    env: &Env,
    vars: &Environment,
    readers: &Readers,
    kept: &mut Kept,
    agent: SpendAgent,
    prices: &PriceTable,
    rates: &str,
    afresh: bool,
    goes_on: &dyn Fn() -> bool,
) -> Option<One> {
    let zone = LedgerCalendar::from_clock(env.clock.as_ref())
        .tz()
        .map_or_else(String::new, |zone| zone.name().to_owned());
    let stores = agent.stores(env, vars);
    let stamp = || Stamp {
        version: VERSION,
        source: source_fingerprint(env, agent, &stores),
        prices: rates.to_owned(),
        zone: zone.clone(),
    };
    let archived = || env.storage.metadata(&AgentArchive::file(agent));
    let before = stamp();
    if !afresh
        && let Some((held, history, ledger)) = kept.0.get(&agent)
        && *held == before
        && *history == archived()
    {
        return Some(One {
            ledger: ledger.clone(),
            incomplete: false,
        });
    }
    let mut saved: Option<Saved> = env
        .storage
        .load(&file(agent))
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|saved: &Saved| [VERSION, UNNUMBERED].contains(&saved.stamp.version));

    let unchanged = !afresh && saved.as_ref().is_some_and(|saved| saved.stamp == before);
    let (ledger, incomplete, persisted) = if unchanged && let Some(saved) = saved.take() {
        let (ledger, safe) = keep(
            env,
            readers,
            agent,
            saved.ledger,
            None,
            true,
            prices,
            goes_on,
        )?;
        (ledger, false, safe)
    } else {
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
        let (live, incomplete) = read(env, agent, &stores, readers, prices);
        // Kept only when it is whole and the store held still meanwhile.
        let stable = !incomplete && stamp() == before;
        // A ledger cut in another time zone has its days elsewhere; its
        // quarter-hours and sessions are still the same moments.
        let previous = saved.map(|mut saved| {
            if saved.stamp.zone != zone {
                saved.ledger.days.clear();
            }
            saved
        });
        let changed = previous
            .as_ref()
            .is_none_or(|saved| saved.stamp != before || saved.ledger != live);
        let bytes = (stable && changed)
            .then(|| {
                serde_json::to_vec(&Saving {
                    stamp: &before,
                    ledger: &live,
                })
                .ok()
            })
            .flatten();
        // The history first: a crash in between leaves the last read, which
        // raises the marks again.
        let (ledger, safe) = keep(
            env,
            readers,
            agent,
            live,
            previous.as_ref().map(|saved| &saved.ledger),
            stable,
            prices,
            goes_on,
        )?;
        if safe && let Some(bytes) = bytes {
            env.storage.save(&file(agent), Some(bytes));
        }
        (ledger, incomplete, stable && safe)
    };

    let ledger = Arc::new(ledger);
    if persisted {
        kept.0.insert(agent, (before, archived(), ledger.clone()));
    } else {
        kept.0.remove(&agent);
    }
    Some(One { ledger, incomplete })
}

/// One agent's ledger for the card of the provider whose mark it borrows: the
/// same readers, cache and kept history as the Token spend page, so that the
/// two cannot count one store two ways. Empty for Claude Code and Codex, which
/// `transcripts` reads, and for an agent with no records here.
pub fn agent(
    env: &Env,
    vars: &Environment,
    readers: &Readers,
    agent: SpendAgent,
    prices: &PriceTable,
) -> UsageLedger {
    if agent.provider().is_some() || agent.stores(env, vars).is_empty() {
        return UsageLedger::empty();
    }
    one(
        env,
        vars,
        readers,
        &mut Kept::default(),
        agent,
        prices,
        &price_fingerprint(prices),
        false,
        &|| true,
    )
    .map_or_else(UsageLedger::empty, |read| Arc::unwrap_or_clone(read.ledger))
}

/// The records an agent's store routes to one provider, as a ledger of their
/// own: omp pass is a login of Oh My Pi's, which records it as `stencil`.
/// Swift's `AgentLedgers.ledger(for:provider:)`. A view of the store, not
/// another one: nothing is kept for it, and the history Pulse keeps of the
/// agent's whole ledger does not apply. Only for the agents read record by
/// record, which keep the provider.
pub fn slice(
    env: &Env,
    vars: &Environment,
    agent: SpendAgent,
    provider: &str,
    prices: &PriceTable,
) -> UsageLedger {
    let stores = agent.stores(env, vars);
    if agent.provider().is_some() || stores.is_empty() {
        return UsageLedger::empty();
    }
    let mut read = read_for_ledger(env, agent.source(), &stores);
    read.records
        .retain(|record| record.provider.as_deref() == Some(provider));
    ledger::build(
        &read.records,
        prices,
        agent.id(),
        agent.price_vendor(),
        LedgerCalendar::from_clock(env.clock.as_ref()),
        LedgerOrigin::LocalTranscripts,
    )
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
        let (ledger, incomplete) = if let Some(provider) = agent.provider() {
            let (ledger, incomplete) = transcripts(env, readers, provider, prices);
            (Arc::new(ledger), incomplete)
        } else {
            let read = one(
                env,
                vars,
                readers,
                kept,
                agent,
                prices,
                &rates,
                afresh,
                &|| goes_on(None),
            )?;
            (read.ledger, read.incomplete)
        };
        scanned.ledgers.insert(agent, ledger);
        if incomplete {
            scanned.incomplete.insert(agent);
        }
    }
    kept.0
        .retain(|agent, _| scanned.ledgers.contains_key(agent));
    Some(scanned)
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;

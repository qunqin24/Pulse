#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::indexing_slicing
    )
)]
pub use pulse_engine::{AgentUsageRecord, TokenTally};
use pulse_platform::Env;
use std::{collections::BTreeMap, path::PathBuf};
pub mod activity;
pub mod agents;
pub mod archive;
pub mod ledger;
pub mod model_summary;
pub mod paths;
pub mod pi;
pub mod readers;
pub mod scan;
pub mod span;
pub mod stores;
pub mod summary;
pub mod support;
#[cfg(test)]
mod test_support;
pub use activity::TokenActivity;
pub use agents::SpendAgent;
pub use model_summary::ModelSpendSummary;
pub use span::SpendSpan;
pub use summary::{Bounds, DayColumn, DayFigures, Ledgers, SpendSummary};
pub type Environment = BTreeMap<String, String>;
pub type Inputs = fn(&Env, &str, &Environment) -> Vec<PathBuf>;
pub type Records = fn(&Env, &str, &[PathBuf]) -> Read;
pub struct Reader {
    pub clients: &'static [&'static str],
    /// None for roots resolved by `paths::inputs`.
    pub inputs: Option<Inputs>,
    pub read: Records,
}
#[derive(Default)]
pub struct Read {
    pub records: Vec<AgentUsageRecord>,
    pub notes: Vec<&'static str>,
    pub reads_own_log: bool,
}
impl From<Vec<AgentUsageRecord>> for Read {
    fn from(records: Vec<AgentUsageRecord>) -> Self {
        Self {
            records,
            ..Default::default()
        }
    }
}
pub fn inputs(env: &Env, client: &str, vars: &Environment) -> Vec<PathBuf> {
    let mut roots = paths::inputs(env, client, vars);
    for r in readers::ALL.iter().filter(|r| r.clients.contains(&client)) {
        if let Some(f) = r.inputs {
            roots.extend(f(env, client, vars));
        }
    }
    roots
}
/// Match AgentLedgers: suppress desktop mirrors only when counting CLI usage too.
pub fn read_for_ledger(env: &Env, client: &str, roots: &[PathBuf]) -> Read {
    if client == "devin-desktop" {
        let mut stores = vec![env.paths.home().join(".local/share/devin/cli/sessions.db")];
        if let Some(roaming) = env.paths.roaming_data() {
            stores.push(roaming.join("devin/cli/sessions.db"));
        }
        return readers::devin_desktop::records_with_authoritative(env, roots, &stores);
    }
    read(env, client, roots)
}
pub fn read(env: &Env, client: &str, roots: &[PathBuf]) -> Read {
    let mut result = Read::default();
    let readers = || readers::ALL.iter().filter(|r| r.clients.contains(&client));
    if client == "mcode" {
        let (native, captures): (Vec<_>, Vec<_>) = roots
            .iter()
            .cloned()
            .partition(|p| p.ends_with(".minimax/v2/sessions"));
        for (id, paths) in [("mcode-native", native), ("mcode", captures)] {
            if let Some(r) = readers::ALL.iter().find(|r| r.clients.contains(&id)) {
                let mut part = (r.read)(env, client, &paths);
                if !part.records.is_empty() {
                    part.reads_own_log = id == "mcode-native";
                    return part;
                }
            }
        }
        return result;
    }
    for r in readers() {
        let part = (r.read)(env, client, roots);
        result.records.extend(part.records);
        result.notes.extend(part.notes);
    }
    result
}

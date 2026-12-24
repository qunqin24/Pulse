//! `pulse-json --json`: the saved readings, in the Mac's `Pulse --json` format.
//! It reads Pulse's settings, its cache and the names of the extensions, and
//! nothing else: no provider, no saved key and no network, and runs nothing.
use crate::extensions::{self, FOLDER};
use pulse_engine::{
    usage_cache::UsageCache,
    usage_report::{StoredRail, encode},
};
use pulse_model::Instant;
use pulse_native::{
    paths::NativePaths,
    settings::{self, Loaded, Settings},
    storage::NativeStorage,
};
use pulse_platform::{Paths, Storage};
use std::{collections::BTreeMap, sync::Arc};

/// The cache, with nothing written back to it.
struct ReadOnly(Arc<dyn Storage>);

impl Storage for ReadOnly {
    fn load(&self, name: &str) -> Option<Vec<u8>> {
        self.0.load(name)
    }
    fn save(&self, _: &str, _: Option<Vec<u8>>) -> bool {
        false
    }
}

/// `names` are the extensions' own, by account id.
fn rail(settings: &Settings, names: BTreeMap<String, String>) -> StoredRail {
    let mut rail = StoredRail {
        accounts: settings.enabled_accounts(),
        labels: names,
        pinned_windows: BTreeMap::new(),
    };
    for account in &settings.accounts {
        if !account.label.trim().is_empty() {
            rail.labels
                .insert(account.id.clone(), account.label.clone());
        }
        if let Some(window) = &account.pinned_window {
            rail.pinned_windows
                .insert(account.id.clone(), window.clone());
        }
    }
    rail
}

fn report(
    settings: &Settings,
    names: BTreeMap<String, String>,
    saved: Arc<dyn Storage>,
    now: Instant,
) -> Option<Vec<u8>> {
    let rail = rail(settings, names);
    let mut cache = UsageCache::new(Arc::new(ReadOnly(saved)));
    let readings = rail
        .accounts
        .iter()
        .filter_map(|account| Some((account.id(), cache.last_reading(account, now)?)))
        .collect();
    encode(&rail, &readings, now)
}

/// The report of this computer, or why there is none.
pub fn json_report() -> Result<Vec<u8>, &'static str> {
    let paths = NativePaths::discover().ok_or("Pulse's data folder could not be found")?;
    let folder = paths.pulse_data().to_owned();
    let settings = match settings::load(&folder) {
        Loaded::Missing => Settings::default(),
        Loaded::Read(settings) => *settings,
        Loaded::Unreadable => return Err("Pulse's settings could not be read"),
    };
    let names = pulse_native::extensions::scan(&folder.join(FOLDER))
        .extensions
        .into_iter()
        .map(|found| (extensions::account(&found.id).id(), found.name))
        .collect();
    let saved = Arc::new(NativeStorage::new(folder));
    report(&settings, names, saved, chrono::Utc::now()).ok_or("the report could not be written")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_engine::usage_cache::FILE;
    use pulse_model::{AccountKey, Kind, ProviderId, ProviderUsage, State, UsageWindow};
    use pulse_platform::replay::MemoryStorage;
    use serde_json::Value;

    #[test]
    fn enabled_accounts_with_what_was_saved_and_nothing_written() {
        let now = chrono::Utc::now();
        let codex = AccountKey::primary(ProviderId::Codex);
        let mut settings = Settings::default();
        let account = settings.entry(&codex);
        account.enabled = true;
        account.label = "Work".into();
        let relay = extensions::account("my-relay");
        settings.entry(&relay).enabled = true;
        let names = BTreeMap::from([(relay.id(), "My relay".to_owned())]);
        settings
            .entry(&AccountKey::primary(ProviderId::Zai))
            .enabled = false;

        let saved = Arc::new(MemoryStorage::default());
        let mut usage = ProviderUsage::new(codex, State::Live, Some(now));
        usage.windows = vec![UsageWindow::new("five", Kind::FiveHour, 0.42, 18_000, None)];
        UsageCache::new(saved.clone()).reconciled(usage, now);
        let held = saved.load(FILE);

        let bytes = report(&settings, names, saved.clone(), now).unwrap();
        let out: Value = serde_json::from_slice(&bytes).unwrap();
        let rows = out["accounts"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1]["id"], "extension#my-relay");
        assert_eq!(rows[1]["name"], "Extension");
        assert_eq!(rows[1]["label"], "My relay");
        assert_eq!(
            rows[1]["settingsURL"],
            "pulse://account/extension%23my-relay"
        );
        assert_eq!(rows[0]["id"], "codex");
        assert_eq!(rows[0]["label"], "Work");
        assert_eq!(rows[0]["settingsURL"], "pulse://account/codex");
        assert_eq!(rows[0]["windows"][0]["usedPercent"], 42);
        assert_eq!(saved.load(FILE), held);

        let none = report(&Settings::default(), BTreeMap::new(), saved, now).unwrap();
        let none: Value = serde_json::from_slice(&none).unwrap();
        assert_eq!(none["accounts"], serde_json::json!([]));
    }
}

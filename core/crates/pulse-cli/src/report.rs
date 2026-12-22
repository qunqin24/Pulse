//! Like UsageReport.run, only read the saved rail and cached readings. Do not
//! construct any provider, credential store, process runner or network client.
use plist::{Dictionary, Value};
use pulse_engine::{
    AccountKey, Instant, ProviderId,
    usage_cache::{FILE, UsageCache},
    usage_report::{StoredRail, display_name, encode},
};
use pulse_platform::{
    Clock, Files, Paths, Storage,
    system::{SystemClock, SystemFiles, SystemPaths},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Write},
    process::ExitCode,
    sync::Arc,
};

#[derive(Deserialize)]
struct Extra {
    provider: ProviderId,
    slot: String,
    label: String,
}

fn strings(prefs: &Dictionary, key: &str) -> Vec<String> {
    prefs
        .get(key)
        .and_then(Value::as_array)
        .and_then(|values| {
            values
                .iter()
                .map(|v| v.as_string().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn names(prefs: &Dictionary, key: &str) -> BTreeMap<String, String> {
    prefs
        .get(key)
        .and_then(Value::as_dictionary)
        .and_then(|d| {
            d.iter()
                .map(|(k, v)| Some((k.clone(), v.as_string()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

fn row_order(left: &str, right: &str) -> std::cmp::Ordering {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::NSString;
        NSString::from_str(left)
            .localizedStandardCompare(&NSString::from_str(right))
            .into()
    }
    #[cfg(not(target_os = "macos"))]
    left.to_lowercase().cmp(&right.to_lowercase())
}

fn rail(prefs: &Dictionary) -> StoredRail {
    let enabled: BTreeSet<_> = strings(prefs, "settings.enabledProviders")
        .into_iter()
        .collect();
    let extras = prefs
        .get("settings.extraAccounts")
        .and_then(Value::as_data)
        .and_then(|bytes| serde_json::from_slice::<Vec<Extra>>(bytes).ok())
        .unwrap_or_default();
    let mut known: BTreeMap<_, _> = ProviderId::ALL
        .iter()
        .copied()
        .filter(|id| *id != ProviderId::PulseExtension)
        .map(|id| (id.raw().to_owned(), AccountKey::primary(id)))
        .collect();
    let mut labels = BTreeMap::new();
    for extra in extras {
        if extra.provider == ProviderId::PulseExtension {
            continue;
        }
        let account = AccountKey {
            provider: extra.provider,
            slot: extra.slot,
        };
        labels.entry(account.id()).or_insert(extra.label);
        known.insert(account.id(), account);
    }
    for (id, name) in names(prefs, "settings.extensionNames") {
        if let Ok(account) = id.parse::<AccountKey>() {
            if account.provider == ProviderId::PulseExtension {
                known.insert(id.clone(), account);
                labels.entry(id).or_insert(name);
            }
        }
    }
    for (id, name) in names(prefs, "settings.accountNames") {
        labels.entry(id).or_insert(name);
    }
    labels.retain(|_, name| !name.trim().is_empty());
    known.retain(|id, _| enabled.contains(id));
    let mut accounts: Vec<_> = strings(prefs, "settings.providerOrder")
        .iter()
        .filter_map(|id| known.remove(id))
        .collect();
    let mut remaining: Vec<_> = known.into_values().collect();
    let row_name = |account: &AccountKey| {
        labels
            .get(&account.id())
            .map(String::as_str)
            .unwrap_or_else(|| display_name(account.provider))
            .trim()
    };
    remaining.sort_by(|a, b| row_order(row_name(a), row_name(b)).then_with(|| a.id().cmp(&b.id())));
    accounts.extend(remaining);
    StoredRail {
        accounts,
        labels,
        pinned_windows: names(prefs, "settings.pinnedWindows"),
    }
}

struct SavedReadings(Option<Vec<u8>>);
impl Storage for SavedReadings {
    fn load(&self, key: &str) -> Option<Vec<u8>> {
        if key == FILE { self.0.clone() } else { None }
    }
    fn save(&self, _: &str, _: Option<Vec<u8>>) -> bool {
        false
    }
}

fn report(files: &dyn Files, paths: &dyn Paths, now: Instant) -> Option<Vec<u8>> {
    let prefs_path = paths
        .home()
        .join("Library/Preferences/io.github.qunqin24.Pulse.plist");
    let prefs = files
        .read(&prefs_path)
        .and_then(|data| Value::from_reader(Cursor::new(data)).ok())
        .and_then(Value::into_dictionary)
        .unwrap_or_default();
    let rail = rail(&prefs);
    let mut readings = BTreeMap::new();
    if !rail.accounts.is_empty() {
        let mut cache = UsageCache::new(Arc::new(SavedReadings(
            files.read(&paths.pulse_data().join(FILE)),
        )));
        for account in &rail.accounts {
            if let Some(reading) = cache.last_reading(account, now) {
                readings.insert(account.id(), reading);
            }
        }
    }
    encode(&rail, &readings, now)
}

pub fn run() -> ExitCode {
    if !cfg!(target_os = "macos") {
        eprintln!("pulse-core: saved Pulse settings are currently supported on macOS only");
        return ExitCode::from(2);
    }
    let Some(mut data) =
        SystemPaths::current().and_then(|paths| report(&SystemFiles, &paths, SystemClock.now()))
    else {
        eprintln!("pulse-core: could not encode the report");
        return ExitCode::FAILURE;
    };
    data.push(b'\n');
    if std::io::stdout().lock().write_all(&data).is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::{MemoryFiles, offline};

    #[cfg(target_os = "macos")]
    #[test]
    fn unlisted_accounts_use_finder_order() {
        assert!(row_order("Work 2", "Work 10").is_lt());
    }

    #[test]
    fn only_enabled_rows_with_saved_order_and_cache_age() {
        let sample: serde_json::Value = serde_json::from_str(include_str!(
            "../../../parity/samples/engine-01/read-balance-only.json"
        ))
        .unwrap();
        let now = sample["input"]["now"].as_str().unwrap().parse().unwrap();
        let env = offline("/home/user".into(), now);
        let paths = env.paths.as_ref();
        let mut files = MemoryFiles::default();
        let read = |files: &MemoryFiles| -> serde_json::Value {
            serde_json::from_slice(&report(files, paths, now).unwrap()).unwrap()
        };
        assert_eq!(read(&files)["accounts"], serde_json::json!([]));
        let mut prefs = Dictionary::new();
        prefs.insert(
            "settings.enabledProviders".into(),
            Value::Array(
                ["deepSeek", "extension#test", "codex#work", "unknown"]
                    .map(Value::from)
                    .into(),
            ),
        );
        prefs.insert(
            "settings.providerOrder".into(),
            Value::Array(
                ["deepSeek", "deepSeek", "codex", "removed"]
                    .map(Value::from)
                    .into(),
            ),
        );
        prefs.insert(
            "settings.extraAccounts".into(),
            Value::Data(br#"[{"provider":"codex","slot":"work","label":"Work"}]"#.to_vec()),
        );
        let mut names = Dictionary::new();
        names.insert("extension#test".into(), Value::from("Demo"));
        prefs.insert("settings.extensionNames".into(), Value::Dictionary(names));
        let mut data = Vec::new();
        Value::Dictionary(prefs)
            .to_writer_binary(&mut data)
            .unwrap();
        files.0.insert(
            paths
                .home()
                .join("Library/Preferences/io.github.qunqin24.Pulse.plist"),
            (data, now),
        );
        files.0.insert(
            paths.pulse_data().join(FILE),
            (
                serde_json::to_vec(&sample["input"]["disk"]["json"]).unwrap(),
                now,
            ),
        );
        let result = read(&files);
        let rows = result["accounts"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["id"], "deepSeek");
        assert_eq!(rows[0]["creditBalance"], "$9.40");
        assert_eq!(rows[0]["ageSeconds"], 300);
        assert_eq!(rows[1]["label"], "Demo");
        assert_eq!(rows[2]["label"], "Work");
        assert!(rows[2].get("observedAt").is_none());
    }
}

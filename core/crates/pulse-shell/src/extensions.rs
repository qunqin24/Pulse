//! The extensions folder as the window sees it: what was found, the pictures of
//! their own, and running one. The rules are in `pulse_native::extensions`.
use pulse_engine::pulse_extension;
use pulse_model::{AccountKey, Instant, ProviderId, ProviderUsage, Unavailability};
use pulse_native::{
    extensions::{self, Extension, Failure, Problem, Reason, Scan},
    proxy::ProxySettings,
};
use std::{
    collections::{BTreeMap, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

pub const FOLDER: &str = "Extensions";
const ICONS: &str = "ExtensionIcons";
/// The puzzle piece, for an extension without a picture of its own.
pub const MARK: &str = "extension";

/// The last look at the folder.
#[derive(Default)]
pub struct Found {
    pub scan: Scan,
    /// Where each one's picture was copied, by id.
    icons: BTreeMap<String, PathBuf>,
}

impl Found {
    pub fn of(&self, account: &AccountKey) -> Option<&Extension> {
        (account.provider == ProviderId::PulseExtension)
            .then(|| self.scan.extensions.iter().find(|e| e.id == account.slot))
            .flatten()
    }

    pub fn accounts(&self) -> Vec<AccountKey> {
        self.scan
            .extensions
            .iter()
            .map(|e| account(&e.id))
            .collect()
    }

    /// An icon's name, or "file:" and where the extension's own picture is.
    pub fn icon(&self, id: &str) -> String {
        self.icons.get(id).map_or_else(
            || MARK.to_owned(),
            |file| format!("file:{}", file.to_string_lossy()),
        )
    }
}

pub fn account(id: &str) -> AccountKey {
    AccountKey {
        provider: ProviderId::PulseExtension,
        slot: id.to_owned(),
    }
}

#[derive(Default)]
pub struct Shelf(Mutex<Arc<Found>>);

impl Shelf {
    pub fn found(&self) -> Arc<Found> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Reads every manifest again; nothing is run. The pictures are copied into
    /// Pulse's own folder, so that the window draws what was there at the scan.
    pub fn scan(&self, data: &Path) {
        let scan = extensions::scan(&data.join(FOLDER));
        let icons = keep_icons(&data.join(ICONS), &scan.extensions);
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(Found { scan, icons });
    }
}

fn keep_icons(folder: &Path, found: &[Extension]) -> BTreeMap<String, PathBuf> {
    let wanted: BTreeMap<String, (PathBuf, &[u8])> = found
        .iter()
        .filter_map(|extension| {
            let bytes = extension.icon.as_deref()?;
            let mut hash = DefaultHasher::new();
            bytes.hash(&mut hash);
            // A changed picture has another name, so no old one stays drawn.
            let file = folder.join(format!("{}-{:016x}.png", extension.id, hash.finish()));
            Some((extension.id.clone(), (file, bytes)))
        })
        .collect();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if wanted.values().all(|(file, _)| *file != entry.path()) {
            let _ = fs::remove_file(entry.path());
        }
    }
    if !wanted.is_empty() {
        let _ = fs::create_dir_all(folder);
    }
    wanted
        .into_iter()
        .filter(|(_, (file, bytes))| file.is_file() || fs::write(file, bytes).is_ok())
        .map(|(id, (file, _))| (id, file))
        .collect()
}

/// Runs one and turns what it printed into a reading.
pub async fn read(
    found: &Found,
    account: AccountKey,
    proxy: &ProxySettings,
    now: impl Fn() -> Instant,
) -> ProviderUsage {
    let Some(extension) = found.of(&account) else {
        return ProviderUsage::unavailable(account, Unavailability::ExtensionMissing);
    };
    // Names and values that are not text could not be passed on by name anyway.
    let inherited: std::collections::HashMap<String, String> = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    let inherited = proxy.process_environment(&inherited).unwrap_or(inherited);
    match extensions::run(extension, &inherited).await {
        Ok(printed) => pulse_extension::reading(&printed, account, now()),
        Err(failure) => ProviderUsage::unavailable(
            account,
            match failure {
                Failure::CouldNotStart => Unavailability::ExtensionMissing,
                Failure::TimedOut => Unavailability::ExtensionTimedOut,
                Failure::Exited => Unavailability::ExtensionFailed,
            },
        ),
    }
}

/// Why a folder could not be used: the key of its sentence, and what goes in it.
pub fn why(problem: &Problem) -> (&'static str, Option<String>) {
    match &problem.reason {
        Reason::NoManifest => ("No pulse-extension.json in this folder.", None),
        Reason::UnreadableManifest => (
            "pulse-extension.json isn't valid JSON, or is missing a field.",
            None,
        ),
        Reason::UnsupportedSchema(version) => (
            "Written for extension schema %@, which this version of Pulse doesn't read.",
            Some(version.to_string()),
        ),
        Reason::InvalidId => (
            "Its id must be lowercase letters, digits, dots, dashes or underscores, 64 at most.",
            None,
        ),
        Reason::MissingName => ("Its name is empty.", None),
        Reason::ProgramOutside => ("Its program has to be inside its own folder.", None),
        Reason::ProgramMissing => (
            "Its program isn't there, or isn't an .exe, .cmd, .bat, .ps1, .py, .js or .mjs file.",
            None,
        ),
        Reason::DuplicateId(id) => (
            "Another extension already uses the id %@.",
            Some(id.clone()),
        ),
    }
}

pub const SAMPLE: &str = "sample-relay";

/// For `--demo`: a folder that is not there, with a program that is never run.
pub fn sample() -> Found {
    let folder = PathBuf::from("/sample/Extensions/sample-relay");
    Found {
        scan: Scan {
            extensions: vec![Extension {
                id: SAMPLE.into(),
                name: "Sample relay".into(),
                program: folder.join("usage.ps1"),
                folder,
                timeout: std::time::Duration::from_secs(20),
                icon: None,
            }],
            problems: vec![Problem {
                folder: "old-relay".into(),
                reason: Reason::UnsupportedSchema(2),
            }],
            listed: true,
        },
        icons: BTreeMap::new(),
    }
}

/// What the sample would print.
pub fn sample_reading(account: AccountKey, now: Instant) -> ProviderUsage {
    let at = |hours: i64| {
        (now - chrono::TimeDelta::hours(hours)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    };
    let series = |values: [f64; 8]| {
        values
            .iter()
            .zip((0..8).rev())
            .map(|(value, hours)| serde_json::json!({"t": at(hours), "v": value}))
            .collect::<Vec<_>>()
    };
    let report = serde_json::json!({
        "schemaVersion": 1,
        "plan": "Team",
        "limits": [
            {"id": "day", "label": "Daily requests", "used": 620, "limit": 1000,
             "resetsAt": at(-7), "windowSeconds": 86400},
            {"id": "month", "label": "Monthly tokens", "usedPercent": 34}
        ],
        "balance": {"amount": 18.4, "currency": "USD"},
        "metrics": [
            {"id": "ttft", "label": "First token", "value": 320, "unit": "ms",
             "history": series([410., 380., 390., 350., 360., 300., 340., 320.])},
            {"id": "ok", "label": "Success rate", "value": 99.2, "unit": "%"}
        ]
    });
    pulse_extension::reading(report.to_string().as_bytes(), account, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_reads() {
        let usage = sample_reading(account(SAMPLE), "2026-12-24T10:00:00Z".parse().unwrap());
        assert_eq!(usage.windows.len(), 2);
        assert_eq!(usage.metrics.len(), 2);
        assert!(usage.metrics[0].has_trend());
        assert!(usage.credit_remaining.is_some());
    }

    #[test]
    fn a_picture_is_copied_and_the_old_one_goes() {
        let data = tempfile::tempdir().unwrap();
        let folder = data.path().join(ICONS);
        let extension = |bytes: &[u8]| Extension {
            icon: Some(bytes.to_vec()),
            ..sample().scan.extensions.remove(0)
        };
        let first = keep_icons(&folder, &[extension(b"one")]);
        let second = keep_icons(&folder, &[extension(b"two")]);
        assert!(!first[SAMPLE].exists() && second[SAMPLE].exists());
        assert!(keep_icons(&folder, &[]).is_empty() && !second[SAMPLE].exists());
    }
}

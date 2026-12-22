//! The Swift actors retain exclusive ownership of the files. Operations
//! return a replacement only for the requested account, never a second copy
//! of the entire app database that could clobber a concurrent update.
use pulse_engine::{
    AccountKey, adaptive_refresh,
    quota_history::QuotaHistory,
    swift_date::unix,
    usage_cache::{UsageCache, decode_reading, encode_reading},
    usage_ledger::{FileCache, TranscriptArchive, TranscriptCacheCodec},
    usage_store_pacing,
};
use pulse_platform::{Storage, replay::MemoryStorage};
use std::sync::Arc;

#[derive(uniffi::Object)]
pub struct TranscriptReader(std::sync::Mutex<pulse_engine::usage_ledger::UsageLedgerReader>);

#[uniffi::export]
impl TranscriptReader {
    #[uniffi::constructor]
    pub fn new(home: String) -> Arc<Self> {
        Arc::new(Self(std::sync::Mutex::new(
            pulse_engine::usage_ledger::UsageLedgerReader::new(home)
                .with_clock(&pulse_platform::system::SystemClock),
        )))
    }

    pub fn scan(
        &self,
        path: String,
        provider: String,
        stamp: Vec<u8>,
        previous: Option<Vec<u8>>,
    ) -> Option<Vec<u8>> {
        let file = std::path::Path::new(&path);
        let id = provider.parse().ok()?;
        let files = pulse_platform::system::SystemFiles;
        let mut reader = self.0.lock().ok()?;
        let scan = reader.parse_growing(
            file,
            id,
            serde_json::from_slice(&stamp).ok()?,
            previous.and_then(|data| serde_json::from_slice(&data).ok()),
            &files,
        );
        serde_json::to_vec(&scan).ok()
    }
}

#[derive(uniffi::Record)]
pub struct AgentRecords {
    pub records: Vec<u8>,
    pub own_log: bool,
    pub has_notes: bool,
}

#[uniffi::export]
pub fn agent_records(home: String, client: String, roots: Vec<String>) -> Option<AgentRecords> {
    use pulse_platform::{
        Clock,
        system::{SystemClock, SystemFiles},
    };
    if !pulse_spend::readers::ALL
        .iter()
        .any(|r| r.clients.contains(&client.as_str()))
    {
        return None;
    }
    let mut env = pulse_platform::replay::offline(home.into(), SystemClock.now());
    env.clock = Arc::new(SystemClock);
    env.files = Arc::new(SystemFiles);
    let paths: Vec<_> = roots.into_iter().map(std::path::PathBuf::from).collect();
    let read = pulse_spend::read_for_ledger(&env, &client, &paths);
    Some(AgentRecords {
        records: serde_json::to_vec(&read.records).ok()?,
        own_log: read.reads_own_log,
        has_notes: !read.notes.is_empty(),
    })
}

#[uniffi::export]
pub fn valid_snapshot(bytes: Vec<u8>, history: bool) -> bool {
    if history {
        QuotaHistory::try_from_json(&bytes).is_some()
    } else {
        pulse_engine::usage_cache::valid_snapshot(&bytes)
    }
}

#[derive(uniffi::Record)]
pub struct RefreshSignals {
    pub activity: Option<f64>,
    pub changed: Option<f64>,
    pub looked: Option<f64>,
    pub visible: bool,
    pub constrained: bool,
    pub watched: bool,
    pub now: f64,
}

#[uniffi::export]
pub fn adaptive(input: RefreshSignals) -> Option<f64> {
    let signals = adaptive_refresh::Signals {
        last_agent_activity: input.activity.and_then(unix),
        last_change: input.changed.and_then(unix),
        last_looked: input.looked.and_then(unix),
        is_panel_visible: input.visible,
        is_constrained: input.constrained,
    };
    Some(adaptive_refresh::interval(
        &signals,
        input.watched,
        unix(input.now)?,
    ))
}

#[uniffi::export]
pub fn timer_wait(waits: Vec<f64>, fixed: Option<f64>, fallback: f64) -> f64 {
    usage_store_pacing::timer_wait(&waits, fixed, fallback)
}

#[derive(uniffi::Record)]
pub struct CacheUpdate {
    pub result: Option<Vec<u8>>,
    pub stored: Vec<u8>,
}

#[uniffi::export]
pub fn cache_update(
    id: String,
    stored: Vec<u8>,
    reading: Option<Vec<u8>>,
    now: f64,
) -> Option<CacheUpdate> {
    let account: AccountKey = id.parse().ok()?;
    let time = unix(now)?;
    if !pulse_engine::usage_cache::valid_snapshot(&stored) {
        return None;
    }
    let storage = Arc::new(MemoryStorage::default());
    storage.save("cache", Some(stored));
    let mut cache = UsageCache::with_file(storage.clone(), "cache");
    let result = if let Some(data) = reading {
        let raw = decode_reading(&data)?;
        if raw.account != account {
            return None;
        }
        Some(encode_reading(&cache.reconciled(raw, time))?)
    } else {
        cache
            .last_reading(&account, time)
            .as_ref()
            .and_then(encode_reading)
    };
    Some(CacheUpdate {
        result,
        stored: storage.load("cache")?,
    })
}

#[uniffi::export]
pub fn history_update(stored: Vec<u8>, reading: Vec<u8>, now: f64) -> Option<Vec<u8>> {
    let mut history = QuotaHistory::try_from_json(&stored)?;
    let raw = decode_reading(&reading)?;
    history.observe(&raw, &raw.account, unix(now)?);
    history.encode_json()
}

#[uniffi::export]
pub fn encode_ledger(json: Vec<u8>) -> Option<Vec<u8>> {
    let cache: FileCache = serde_json::from_slice(&json).ok()?;
    Some(TranscriptCacheCodec::encode(&cache))
}

#[uniffi::export]
pub fn decode_ledger(bytes: Vec<u8>) -> Option<Vec<u8>> {
    serde_json::to_vec(&TranscriptCacheCodec::decode(&bytes)?).ok()
}

#[uniffi::export]
pub fn archive_data(json: Vec<u8>) -> Option<Vec<u8>> {
    let archive: TranscriptArchive = serde_json::from_slice(&json).ok()?;
    if archive.format > TranscriptArchive::CURRENT_FORMAT {
        return None;
    }
    // Foundation's reference date uses a smaller epoch. Converting to Unix
    // and back rounds some timestamps by a fraction of a microsecond.
    let original: serde_json::Value = serde_json::from_slice(&json).ok()?;
    let mut value = serde_json::to_value(&archive).ok()?;
    for (key, entry) in value.get_mut("files")?.as_object_mut()? {
        if let Some(kept) = original.get("files")?.get(key)?.get("kept") {
            entry.as_object_mut()?.insert("kept".into(), kept.clone());
        }
    }
    serde_json::to_vec(&value).ok()
}

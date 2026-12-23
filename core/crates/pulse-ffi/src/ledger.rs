//! Ledgers across the boundary: pricing, the other readers' stores and the
//! rollups a card asks for. Records, not JSON; instants are reference seconds.
use crate::calc::{BandRecord, CostRecord, PriceBook, TallyRecord, instant, reference, tally};
use pulse_engine::{
    Instant,
    tokens::{TokenCost, TokenTally},
    usage_ledger::{
        Buckets, CacheReading, FileEntry, LedgerCalendar, LedgerDay, LedgerOrigin, LedgerSession,
        LedgerSlot, ProjectIdentity, ReplyTiming, SlotTimings, Stamp, UsageLedger,
        UsageLedgerReader,
    },
};
use pulse_platform::{Files, system::SystemFiles};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone, uniffi::Record)]
pub struct TimingRecord {
    pub output_tokens: i64,
    pub seconds: f64,
    pub replies: i64,
    pub first_token_seconds: f64,
    pub first_token_turns: i64,
}

#[derive(uniffi::Record)]
pub struct SlotRecord {
    pub start: f64,
    pub tokens: i64,
    pub cost: f64,
    pub unpriced_tokens: i64,
    pub models: HashMap<String, TallyRecord>,
    pub timings: HashMap<String, TimingRecord>,
    pub model_costs: HashMap<String, f64>,
}

#[derive(uniffi::Record)]
pub struct DayRecord {
    pub date: f64,
    pub tokens: i64,
    pub cost: f64,
    pub unpriced_tokens: i64,
    pub models: HashMap<String, i64>,
    pub tally: TallyRecord,
    pub model_tallies: HashMap<String, TallyRecord>,
    pub model_costs: HashMap<String, CostRecord>,
    pub unclassified: HashMap<String, i64>,
}

#[derive(uniffi::Record)]
pub struct ProjectRecord {
    /// `directory`, `label` or `source`.
    pub kind: String,
    pub value: String,
    pub name: String,
}

#[derive(uniffi::Record)]
pub struct SessionDayRecord {
    pub date: f64,
    pub tokens: i64,
    pub cost: f64,
    pub unpriced_tokens: i64,
}

#[derive(uniffi::Record)]
pub struct SessionRecord {
    pub id: String,
    pub name: String,
    pub title: Option<String>,
    pub is_review: bool,
    pub project: Option<ProjectRecord>,
    pub start: f64,
    pub end: f64,
    pub tokens: i64,
    pub cost: f64,
    pub unpriced_tokens: i64,
    pub slots: Vec<SlotRecord>,
    pub days: Vec<SessionDayRecord>,
}

#[derive(uniffi::Record)]
pub struct LedgerRecord {
    pub origin: String,
    pub currency: Option<String>,
    pub has_aggregate_timing: bool,
    pub has_partial_counts: bool,
    pub reports_cache_reads: bool,
    pub days: Vec<DayRecord>,
    pub earliest: Option<f64>,
    pub unpriced_models: Vec<String>,
    pub model_names: HashMap<String, String>,
    pub slots: Vec<SlotRecord>,
    pub sessions: Vec<SessionRecord>,
}

fn tally_record(t: &TokenTally) -> TallyRecord {
    TallyRecord {
        input: t.input,
        cache_write: t.cache_write,
        cache_read: t.cache_read,
        output: t.output,
        cache_write_1h: t.cache_write1h,
        replies_without_cache_fields: t.replies_without_cache_fields,
        bands: t
            .context_bands
            .iter()
            .map(|(&band, t)| BandRecord {
                band,
                input: t.input,
                cache_write: t.cache_write,
                cache_read: t.cache_read,
                output: t.output,
                cache_write_1h: t.cache_write1h,
            })
            .collect(),
    }
}

fn timing(t: &TimingRecord) -> ReplyTiming {
    ReplyTiming {
        output_tokens: t.output_tokens,
        seconds: t.seconds,
        replies: t.replies,
        first_token_seconds: t.first_token_seconds,
        first_token_turns: t.first_token_turns,
    }
}

fn slot_record(s: &LedgerSlot) -> SlotRecord {
    SlotRecord {
        start: reference(s.start),
        tokens: s.tokens,
        cost: s.cost,
        unpriced_tokens: s.unpriced_tokens,
        models: s
            .models
            .iter()
            .map(|(k, v)| (k.clone(), tally_record(v)))
            .collect(),
        timings: s
            .timings
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    TimingRecord {
                        output_tokens: v.output_tokens,
                        seconds: v.seconds,
                        replies: v.replies,
                        first_token_seconds: v.first_token_seconds,
                        first_token_turns: v.first_token_turns,
                    },
                )
            })
            .collect(),
        model_costs: s.model_costs.iter().map(|(k, v)| (k.clone(), *v)).collect(),
    }
}

fn slot(s: &SlotRecord) -> Option<LedgerSlot> {
    let mut out = LedgerSlot::new(instant(s.start)?, s.tokens, s.cost);
    out.unpriced_tokens = s.unpriced_tokens;
    out.models = s
        .models
        .iter()
        .map(|(k, v)| (k.clone(), tally(v)))
        .collect();
    out.timings = s
        .timings
        .iter()
        .map(|(k, v)| (k.clone(), timing(v)))
        .collect();
    out.model_costs = s.model_costs.iter().map(|(k, v)| (k.clone(), *v)).collect();
    Some(out)
}

fn day_record(d: &LedgerDay) -> DayRecord {
    DayRecord {
        date: reference(d.date),
        tokens: d.tokens,
        cost: d.cost,
        unpriced_tokens: d.unpriced_tokens,
        models: d.models.iter().map(|(k, v)| (k.clone(), *v)).collect(),
        tally: tally_record(&d.tally),
        model_tallies: d
            .model_tallies
            .iter()
            .map(|(k, v)| (k.clone(), tally_record(v)))
            .collect(),
        model_costs: d
            .model_costs
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    CostRecord {
                        input: v.input,
                        cache_write: v.cache_write,
                        cache_read: v.cache_read,
                        output: v.output,
                    },
                )
            })
            .collect(),
        unclassified: d
            .model_unclassified_tokens
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect(),
    }
}

fn day(d: &DayRecord) -> Option<LedgerDay> {
    let mut out = LedgerDay::new(
        instant(d.date)?,
        d.tokens,
        d.cost,
        d.unpriced_tokens,
        d.models.iter().map(|(k, v)| (k.clone(), *v)).collect(),
    );
    out.tally = tally(&d.tally);
    out.model_tallies = d
        .model_tallies
        .iter()
        .map(|(k, v)| (k.clone(), tally(v)))
        .collect();
    out.model_costs = d
        .model_costs
        .iter()
        .map(|(k, v)| {
            (
                k.clone(),
                TokenCost {
                    input: v.input,
                    cache_write: v.cache_write,
                    cache_read: v.cache_read,
                    output: v.output,
                },
            )
        })
        .collect();
    out.model_unclassified_tokens = d
        .unclassified
        .iter()
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    Some(out)
}

fn session_record(s: &LedgerSession) -> SessionRecord {
    SessionRecord {
        id: s.id.clone(),
        name: s.name.clone(),
        title: s.title.clone(),
        is_review: s.is_review,
        project: s.project.as_ref().map(|p| {
            let (kind, value) = match &p.identity {
                ProjectIdentity::Directory { _0 } => ("directory", _0),
                ProjectIdentity::Label { _0 } => ("label", _0),
                ProjectIdentity::Source { _0 } => ("source", _0),
            };
            ProjectRecord {
                kind: kind.to_owned(),
                value: value.clone(),
                name: p.name.clone(),
            }
        }),
        start: reference(s.start),
        end: reference(s.end),
        tokens: s.tokens,
        cost: s.cost,
        unpriced_tokens: s.unpriced_tokens,
        slots: s.slots.iter().map(slot_record).collect(),
        days: s
            .days
            .iter()
            .map(|d| SessionDayRecord {
                date: reference(d.date),
                tokens: d.tokens,
                cost: d.cost,
                unpriced_tokens: d.unpriced_tokens,
            })
            .collect(),
    }
}

fn ledger_record(l: &UsageLedger) -> LedgerRecord {
    LedgerRecord {
        origin: match l.origin {
            LedgerOrigin::LocalTranscripts => "localTranscripts",
            LedgerOrigin::ImportedRecords => "importedRecords",
            LedgerOrigin::ProviderStatistics => "providerStatistics",
            LedgerOrigin::ProviderLogs => "providerLogs",
        }
        .to_owned(),
        currency: l.currency.clone(),
        has_aggregate_timing: l.has_aggregate_timing,
        has_partial_counts: l.has_partial_counts,
        reports_cache_reads: l.reports_cache_reads,
        days: l.days.iter().map(day_record).collect(),
        earliest: l.earliest.map(reference),
        unpriced_models: l.unpriced_models.clone(),
        model_names: l
            .model_names
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        slots: l.slots.iter().map(slot_record).collect(),
        sessions: l.sessions.iter().map(session_record).collect(),
    }
}

fn origin(name: &str) -> LedgerOrigin {
    match name {
        "importedRecords" => LedgerOrigin::ImportedRecords,
        "providerStatistics" => LedgerOrigin::ProviderStatistics,
        "providerLogs" => LedgerOrigin::ProviderLogs,
        _ => LedgerOrigin::LocalTranscripts,
    }
}

/// The parts of a ledger the caller sent; sessions never come back this way.
fn ledger(record: &LedgerRecord) -> UsageLedger {
    let mut out = UsageLedger::empty();
    out.origin = origin(&record.origin);
    out.currency.clone_from(&record.currency);
    out.has_aggregate_timing = record.has_aggregate_timing;
    out.has_partial_counts = record.has_partial_counts;
    out.reports_cache_reads = record.reports_cache_reads;
    out.days = record.days.iter().filter_map(day).collect();
    out.earliest = record.earliest.and_then(instant);
    out.unpriced_models.clone_from(&record.unpriced_models);
    out.model_names = record
        .model_names
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    out.slots = record.slots.iter().filter_map(slot).collect();
    out
}

/// Nil for a zone this side does not know, which leaves the work to Swift.
fn calendar(zone: &str) -> Option<LedgerCalendar> {
    zone.parse::<chrono_tz::Tz>()
        .ok()
        .map(LedgerCalendar::in_zone)
}

// MARK: - Pricing

#[derive(uniffi::Record)]
pub struct BucketRecord {
    pub key: String,
    pub models: HashMap<String, TallyRecord>,
}

#[derive(uniffi::Record)]
pub struct SlotTimingRecord {
    pub key: String,
    pub models: HashMap<String, TimingRecord>,
}

fn buckets(records: &[BucketRecord]) -> Buckets {
    records
        .iter()
        .map(|b| {
            (
                b.key.clone(),
                b.models
                    .iter()
                    .map(|(m, t)| (m.clone(), tally(t)))
                    .collect(),
            )
        })
        .collect()
}

#[uniffi::export]
pub fn priced_ledger(
    book: Arc<PriceBook>,
    days: Vec<BucketRecord>,
    timings: Vec<SlotTimingRecord>,
    zone: String,
    vendor: Option<String>,
) -> Option<LedgerRecord> {
    let timings: SlotTimings = timings
        .iter()
        .map(|b| {
            (
                b.key.clone(),
                b.models
                    .iter()
                    .map(|(m, t)| (m.clone(), timing(t)))
                    .collect(),
            )
        })
        .collect();
    Some(ledger_record(&UsageLedgerReader::price(
        &buckets(&days),
        &book.table,
        calendar(&zone)?,
        vendor.as_deref(),
        &timings,
    )))
}

#[derive(uniffi::Record)]
pub struct FileRecord {
    pub path: String,
    pub days: Vec<BucketRecord>,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub is_review: bool,
}

#[uniffi::export]
pub fn transcript_sessions(
    book: Arc<PriceBook>,
    files: Vec<FileRecord>,
    provider: String,
    zone: String,
) -> Option<Vec<SessionRecord>> {
    let entries: BTreeMap<String, FileEntry> = files
        .iter()
        .map(|f| {
            (
                f.path.clone(),
                FileEntry {
                    days: buckets(&f.days),
                    title: f.title.clone(),
                    cwd: f.cwd.clone(),
                    is_review: Some(f.is_review),
                    stamp: Stamp::default(),
                    timings: None,
                    replies: None,
                    running_totals: None,
                    checked_counts: None,
                },
            )
        })
        .collect();
    let reader = UsageLedgerReader::new(String::new()).with_calendar(calendar(&zone)?);
    Some(
        reader
            .transcript_sessions(&entries, provider.parse().ok()?, &book.table)
            .iter()
            .map(session_record)
            .collect(),
    )
}

#[derive(uniffi::Record)]
pub struct AgentRecord {
    pub timestamp: f64,
    pub model: String,
    pub tally: TallyRecord,
    pub session_id: Option<String>,
    pub session_name: Option<String>,
    pub title: Option<String>,
    pub project: Option<String>,
    pub deduplication_id: Option<String>,
    pub unclassified_tokens: i64,
    pub is_aggregate: bool,
    pub is_partial: bool,
}

#[uniffi::export]
pub fn agent_ledger(
    book: Arc<PriceBook>,
    records: Vec<AgentRecord>,
    namespace: String,
    vendor: Option<String>,
    imported: bool,
    zone: String,
) -> Option<LedgerRecord> {
    let records: Vec<pulse_spend::AgentUsageRecord> = records
        .into_iter()
        .filter_map(|r| {
            Some(pulse_spend::AgentUsageRecord {
                timestamp: instant(r.timestamp)?,
                model: r.model,
                tally: tally(&r.tally),
                session_id: r.session_id,
                session_name: r.session_name,
                title: r.title,
                project: r.project,
                deduplication_id: r.deduplication_id,
                unclassified_tokens: r.unclassified_tokens,
                is_aggregate: r.is_aggregate,
                is_partial: r.is_partial,
                ..Default::default()
            })
        })
        .collect();
    Some(ledger_record(&pulse_spend::ledger::build(
        &records,
        &book.table,
        &namespace,
        vendor.as_deref(),
        calendar(&zone)?,
        if imported {
            LedgerOrigin::ImportedRecords
        } else {
            LedgerOrigin::LocalTranscripts
        },
    )))
}

// MARK: - The other stores

/// One OpenCode-shaped database's counters, kept between scans.
#[derive(Default, uniffi::Object)]
pub struct OpenCodeScan(Mutex<pulse_spend::stores::OpenCodeIndex>);

#[uniffi::export]
impl OpenCodeScan {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// How many body bytes have been read, over every scan so far.
    pub fn bytes_fetched(&self) -> u64 {
        self.0.lock().map_or(0, |i| i.bytes_fetched as u64)
    }

    pub fn ledger(
        &self,
        book: Arc<PriceBook>,
        path: String,
        vendor: Option<String>,
        zone: String,
    ) -> Option<LedgerRecord> {
        let pricing = pulse_spend::stores::Pricing {
            prices: &book.table,
            calendar: calendar(&zone)?,
        };
        let mut index = self.0.lock().ok()?;
        Some(ledger_record(&pulse_spend::stores::open_code(
            &SystemFiles,
            &PathBuf::from(path),
            &pricing,
            vendor.as_deref(),
            &mut index,
        )))
    }
}

/// Directories listed as `FileManager` lists them: links on the way are
/// resolved, and a directory that is itself a link lists nothing. A walk of a
/// tree (`FileManager.enumerator`) also leaves out every link it meets.
struct FoundationListing {
    walking: bool,
}

impl Files for FoundationListing {
    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        SystemFiles.read(path)
    }
    fn list(&self, path: &Path) -> Vec<PathBuf> {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() => std::fs::canonicalize(path)
                .map(|real| {
                    // The walk's caller has already resolved its root.
                    let base = if self.walking { path } else { &real };
                    let mut entries = SystemFiles.list(base);
                    if self.walking {
                        entries.retain(|entry| !entry.is_symlink());
                    }
                    entries
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }
    fn exists(&self, path: &Path) -> bool {
        SystemFiles.exists(path)
    }
    fn is_file(&self, path: &Path) -> bool {
        SystemFiles.is_file(path)
    }
    fn canonical(&self, path: &Path) -> PathBuf {
        SystemFiles.canonical(path)
    }
    fn modified(&self, path: &Path) -> Option<Instant> {
        SystemFiles.modified(path)
    }
}

/// `store` is `kimiCLI`, `grok` or `devinCLI`.
#[uniffi::export]
pub fn store_ledger(
    book: Arc<PriceBook>,
    store: String,
    roots: Vec<String>,
    zone: String,
) -> Option<LedgerRecord> {
    let pricing = pulse_spend::stores::Pricing {
        prices: &book.table,
        calendar: calendar(&zone)?,
    };
    let roots: Vec<PathBuf> = roots.into_iter().map(PathBuf::from).collect();
    let ledger = match store.as_str() {
        "kimiCLI" => {
            pulse_spend::stores::kimi(&FoundationListing { walking: true }, &roots, &pricing)
        }
        "grok" => pulse_spend::stores::grok(
            &FoundationListing { walking: false },
            roots.first()?,
            &pricing,
        ),
        "devinCLI" => pulse_spend::stores::devin_cli(roots.first()?, &pricing),
        _ => return None,
    };
    Some(ledger_record(&ledger))
}

// MARK: - Rollups

#[derive(uniffi::Record)]
pub struct TotalRecord {
    pub tokens: i64,
    pub cost: f64,
    pub unpriced: i64,
}

#[uniffi::export]
pub fn ledger_spend(record: LedgerRecord, since: f64) -> Option<TotalRecord> {
    let (tokens, cost) = ledger(&record).spend(instant(since)?);
    Some(TotalRecord {
        tokens,
        cost,
        unpriced: 0,
    })
}

#[uniffi::export]
pub fn ledger_cost(record: LedgerRecord, from: f64, to: f64) -> Option<f64> {
    Some(ledger(&record).cost(instant(from)?, instant(to)?))
}

#[uniffi::export]
pub fn ledger_tokens(record: LedgerRecord, from: f64, to: f64) -> Option<f64> {
    Some(ledger(&record).tokens(instant(from)?, instant(to)?))
}

#[derive(uniffi::Record)]
pub struct MoneyAnswer {
    /// Nil when a slot with work kept no per-model detail.
    pub amount: Option<f64>,
}

/// `models`: the ids the caller's filter accepts.
#[uniffi::export]
pub fn ledger_cost_models(
    record: LedgerRecord,
    from: f64,
    to: f64,
    models: Vec<String>,
) -> Option<MoneyAnswer> {
    let models: std::collections::HashSet<String> = models.into_iter().collect();
    Some(MoneyAnswer {
        amount: ledger(&record).cost_models(instant(from)?, instant(to)?, |m| models.contains(m)),
    })
}

/// Totals over `record.days` as given.
#[uniffi::export]
pub fn ledger_totals(record: LedgerRecord) -> TotalRecord {
    let (tokens, cost, unpriced) = UsageLedger::total_days(&ledger(&record).days);
    TotalRecord {
        tokens,
        cost,
        unpriced,
    }
}

/// The dates of the last `count` calendar days, the quiet ones included.
#[uniffi::export]
pub fn ledger_recent(record: LedgerRecord, count: i64, now: f64, zone: String) -> Option<Vec<f64>> {
    Some(
        ledger(&record)
            .recent(count, instant(now)?, calendar(&zone)?)
            .iter()
            .map(|d| reference(d.date))
            .collect(),
    )
}

#[derive(uniffi::Record)]
pub struct CacheRecord {
    /// `measured`, `unrecorded` or `unvouched`.
    pub state: String,
    pub tally: Option<TallyRecord>,
}

/// Over `record.days` as given.
#[uniffi::export]
pub fn ledger_cache_reading(record: LedgerRecord) -> CacheRecord {
    let ledger = ledger(&record);
    let (state, tally) = match ledger.cache_reading(&ledger.days) {
        CacheReading::Measured(t) => ("measured", Some(tally_record(&t))),
        CacheReading::Unrecorded => ("unrecorded", None),
        CacheReading::Unvouched => ("unvouched", None),
    };
    CacheRecord {
        state: state.to_owned(),
        tally,
    }
}

#[derive(uniffi::Record)]
pub struct CacheRateRecord {
    pub name: String,
    pub rate: f64,
    pub input_tokens: i64,
}

/// Like the two below: `record.days` holds at least the last `count` days.
#[uniffi::export]
pub fn ledger_cache_rates(
    record: LedgerRecord,
    count: i64,
    now: f64,
    zone: String,
) -> Option<Vec<CacheRateRecord>> {
    Some(
        ledger(&record)
            .cache_hit_rates_by_model(count, instant(now)?, calendar(&zone)?)
            .into_iter()
            .map(|r| CacheRateRecord {
                name: r.name,
                rate: r.rate,
                input_tokens: r.input_tokens,
            })
            .collect(),
    )
}

#[derive(uniffi::Record)]
pub struct SpeedRecord {
    pub name: String,
    pub tokens_per_second: Option<f64>,
    pub first_token: Option<f64>,
    pub output_tokens: i64,
}

#[uniffi::export]
pub fn ledger_speeds(record: LedgerRecord, since: f64) -> Option<Vec<SpeedRecord>> {
    Some(
        ledger(&record)
            .output_speeds_by_model(instant(since)?)
            .into_iter()
            .map(|s| SpeedRecord {
                name: s.name,
                tokens_per_second: s.tokens_per_second,
                first_token: s.first_token,
                output_tokens: s.output_tokens,
            })
            .collect(),
    )
}

#[derive(uniffi::Record)]
pub struct ShareRecord {
    pub name: String,
    pub tokens: i64,
    pub share: f64,
}

#[uniffi::export]
pub fn ledger_shares(
    record: LedgerRecord,
    count: i64,
    now: f64,
    zone: String,
) -> Option<Vec<ShareRecord>> {
    Some(
        ledger(&record)
            .model_shares(count, instant(now)?, calendar(&zone)?)
            .into_iter()
            .map(|s| ShareRecord {
                name: s.name,
                tokens: s.tokens,
                share: s.share,
            })
            .collect(),
    )
}

#[derive(uniffi::Record)]
pub struct TopModelRecord {
    pub found: Option<ShareRecord>,
}

#[uniffi::export]
pub fn ledger_top_model(
    record: LedgerRecord,
    count: i64,
    now: f64,
    zone: String,
) -> Option<TopModelRecord> {
    let found = ledger(&record)
        .top_model(count, instant(now)?, calendar(&zone)?)
        .map(|(name, share)| ShareRecord {
            name,
            tokens: 0,
            share,
        });
    Some(TopModelRecord { found })
}

#[uniffi::export]
pub fn ledger_add(records: Vec<LedgerRecord>, zone: String) -> Option<LedgerRecord> {
    let ledgers: Vec<UsageLedger> = records.iter().map(ledger).collect();
    Some(ledger_record(&UsageLedger::adding(
        &ledgers,
        calendar(&zone)?,
    )))
}

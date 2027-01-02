//! The small calculations the Mac asks for while drawing: forecasts, prices
//! and money. Values cross as records, never as JSON.
//!
//! Every instant is seconds since 2001-01-01, Foundation's reference date, so
//! a Swift `Date` arrives with all of its precision.
use pulse_engine::{
    BalanceDenominator, Estimate, Instant, Kind, ModelPrice, ProviderId, UsageWindow,
    budget_estimate::{BudgetEstimator, ModelFilter},
    money::{ExchangeRates, Money},
    prices::{ContextTier, CustomModelPrice, ModelPriceLookup, ModelPrices},
    reset_watch,
    tokens::TokenTally,
    usage_ledger::LedgerSlot,
};
use pulse_providers::{BalanceBasis, DeepSeekBaseline, DeepSeekMark};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};

const REFERENCE: i64 = 978_307_200;

pub(crate) fn instant(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let whole = seconds.floor();
    // Truncated to the nanosecond; a Date in this century resolves 100 ns.
    let nanos = ((seconds - whole) * 1e9).round() as u32;
    Instant::from_timestamp(
        (whole as i64)
            .checked_add(REFERENCE)?
            .checked_add(i64::from(nanos / 1_000_000_000))?,
        nanos % 1_000_000_000,
    )
}

pub(crate) fn reference(at: Instant) -> f64 {
    (at.timestamp() - REFERENCE) as f64 + f64::from(at.timestamp_subsec_nanos()) / 1e9
}

// MARK: - Windows

#[derive(Clone, uniffi::Record)]
pub struct WindowRecord {
    pub id: String,
    /// The Swift case name; `other_seconds` belongs to `"other"`.
    pub kind: String,
    pub other_seconds: i64,
    pub scope: Option<String>,
    pub used_fraction: f64,
    pub window_seconds: i64,
    pub resets_at: Option<f64>,
    pub reports_length: bool,
    pub is_exhausted: bool,
    pub reports_exhaustion: bool,
}

pub(crate) fn kind(name: &str, other_seconds: i64) -> Kind {
    match name {
        "fiveHour" => Kind::FiveHour,
        "weekly" => Kind::Weekly,
        "spend" => Kind::Spend,
        "balance" => Kind::Balance,
        "daily" => Kind::Daily,
        "messages" => Kind::Messages,
        "monthly" => Kind::Monthly,
        "topUp" => Kind::TopUp,
        "credits" => Kind::Credits,
        "sharedCredits" => Kind::SharedCredits,
        "planCredits" => Kind::PlanCredits,
        "dedicatedCredits" => Kind::DedicatedCredits,
        "rewardCredits" => Kind::RewardCredits,
        _ => Kind::Other {
            seconds: other_seconds,
        },
    }
}

pub(crate) fn window(record: &WindowRecord) -> UsageWindow {
    let mut window = UsageWindow::new(
        record.id.clone(),
        kind(&record.kind, record.other_seconds),
        record.used_fraction,
        record.window_seconds,
        record.resets_at.and_then(instant),
    );
    window.scope.clone_from(&record.scope);
    window.reports_length = record.reports_length;
    window.is_exhausted = record.is_exhausted;
    window.reports_exhaustion = record.reports_exhaustion;
    window
}

// MARK: - Forecasts

#[derive(uniffi::Record)]
pub struct BurnReading {
    pub exhausts_before_reset: bool,
    pub time_to_exhaustion: Option<f64>,
}

#[uniffi::export]
pub fn burn_rate(record: WindowRecord, observed_at: f64, now: f64) -> Option<BurnReading> {
    let reading = pulse_engine::burn_rate::BurnRate::reading_for_window(
        &window(&record),
        instant(observed_at)?,
        instant(now)?,
    )?;
    Some(BurnReading {
        exhausts_before_reset: reading.exhausts_before_reset,
        time_to_exhaustion: reading.time_to_exhaustion,
    })
}

#[derive(uniffi::Record)]
pub struct ModelFilterRecord {
    pub prefixes: Vec<String>,
    pub excluded_prefixes: Vec<String>,
    pub excluded_words: Vec<String>,
    pub word: Option<String>,
}

#[uniffi::export]
pub fn model_filter(
    provider: String,
    record: WindowRecord,
    sibling_ids: Vec<String>,
) -> Option<ModelFilterRecord> {
    let siblings: Vec<UsageWindow> = sibling_ids
        .into_iter()
        .map(|id| UsageWindow::new(id, Kind::Weekly, 0.0, 0, None))
        .collect();
    let filter = BudgetEstimator::model_filter(
        &window(&record),
        provider.parse::<ProviderId>().ok()?,
        &siblings,
    )?;
    Some(ModelFilterRecord {
        prefixes: filter.prefixes,
        excluded_prefixes: filter.excluded_prefixes,
        excluded_words: filter.excluded_words,
        word: filter.word,
    })
}

#[derive(uniffi::Record)]
pub struct BudgetSlotRecord {
    pub start: f64,
    pub tokens: i64,
    pub cost: f64,
    pub unpriced_tokens: i64,
    pub has_models: bool,
    pub model_costs: HashMap<String, f64>,
}

#[derive(uniffi::Record)]
pub struct BudgetRecord {
    pub full: f64,
    pub remaining: f64,
    pub spent: f64,
}

/// `slots`: the ledger's first one, then those overlapping the window.
#[uniffi::export]
pub fn budget_estimate(
    record: WindowRecord,
    slots: Vec<BudgetSlotRecord>,
    observed_at: Option<f64>,
    filter: Option<ModelFilterRecord>,
    now: f64,
) -> Option<BudgetRecord> {
    let slots: Vec<LedgerSlot> = slots
        .into_iter()
        .filter_map(|slot| {
            let mut out = LedgerSlot::new(instant(slot.start)?, slot.tokens, slot.cost);
            out.unpriced_tokens = slot.unpriced_tokens;
            if slot.has_models {
                out.models.insert(String::new(), TokenTally::default());
            }
            out.model_costs = slot.model_costs.into_iter().collect();
            Some(out)
        })
        .collect();
    let filter = filter.map(|f| ModelFilter {
        prefixes: f.prefixes,
        excluded_prefixes: f.excluded_prefixes,
        excluded_words: f.excluded_words,
        word: f.word,
    });
    let estimate = BudgetEstimator::estimate(
        &window(&record),
        &slots,
        observed_at.and_then(instant),
        filter.as_ref(),
        instant(now)?,
    )?;
    Some(BudgetRecord {
        full: estimate.full,
        remaining: estimate.remaining,
        spent: estimate.spent,
    })
}

#[derive(uniffi::Record)]
pub struct BalanceWindowRecord {
    pub used_fraction: f64,
    /// `sinceTopUp` or `yourBudget`.
    pub estimate: String,
    pub denominator: f64,
}

#[uniffi::export]
pub fn balance_window(
    balance: f64,
    currency: String,
    basis: String,
    budget: Option<f64>,
    peak: f64,
    is_exhausted: bool,
) -> Option<BalanceWindowRecord> {
    let basis = match basis.as_str() {
        "sinceTopUp" => BalanceBasis::SinceTopUp,
        "budget" => BalanceBasis::Budget,
        _ => BalanceBasis::BalanceOnly,
    };
    let window = pulse_engine::balance_ring::BalanceRing::window(
        balance,
        &currency,
        basis,
        budget,
        peak,
        is_exhausted,
    )?;
    let BalanceDenominator { amount, .. } = window.balance_denominator?;
    Some(BalanceWindowRecord {
        used_fraction: window.used_fraction,
        estimate: match window.estimate? {
            Estimate::SinceTopUp => "sinceTopUp",
            _ => "yourBudget",
        }
        .to_owned(),
        denominator: amount,
    })
}

#[derive(uniffi::Record)]
pub struct BalanceMarkRecord {
    pub peak: f64,
    pub set_at: f64,
}

#[uniffi::export]
pub fn balance_mark(
    previous: Option<BalanceMarkRecord>,
    balance: f64,
    now: f64,
) -> Option<BalanceMarkRecord> {
    let previous = previous.and_then(|m| {
        Some(DeepSeekMark {
            peak: m.peak,
            set_at: instant(m.set_at)?,
        })
    });
    let mark = DeepSeekBaseline::advanced(previous, balance, instant(now)?);
    Some(BalanceMarkRecord {
        peak: mark.peak,
        set_at: reference(mark.set_at),
    })
}

#[derive(uniffi::Record)]
pub struct SeenRecord {
    pub id: String,
    pub fraction: f64,
    pub resets_at: Option<f64>,
}

#[derive(uniffi::Record)]
pub struct ResetRecord {
    pub reset: bool,
    pub seen: Vec<SeenRecord>,
}

#[uniffi::export]
pub fn reset_watch(
    seen: Vec<SeenRecord>,
    windows: Vec<WindowRecord>,
    now: f64,
) -> Option<ResetRecord> {
    let mut held: BTreeMap<String, reset_watch::Seen> = seen
        .into_iter()
        .map(|s| {
            (
                s.id,
                reset_watch::Seen {
                    fraction: s.fraction,
                    resets_at: s.resets_at.and_then(instant),
                },
            )
        })
        .collect();
    let windows: Vec<UsageWindow> = windows.iter().map(window).collect();
    let reset = reset_watch::turned_over(&mut held, &windows, instant(now)?);
    Some(ResetRecord {
        reset,
        seen: held
            .into_iter()
            .map(|(id, s)| SeenRecord {
                id,
                fraction: s.fraction,
                resets_at: s.resets_at.map(reference),
            })
            .collect(),
    })
}

// MARK: - Prices

#[derive(Clone, uniffi::Record)]
pub struct RateRecord {
    pub threshold: i64,
    pub input: f64,
    pub output: f64,
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
}

#[derive(Clone, uniffi::Record)]
pub struct PriceRecord {
    pub input: f64,
    pub output: f64,
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
    pub name: Option<String>,
    pub tiers: Option<Vec<RateRecord>>,
}

pub(crate) fn price(record: &PriceRecord) -> ModelPrice {
    ModelPrice {
        input: record.input,
        output: record.output,
        cache_read: record.cache_read,
        cache_write: record.cache_write,
        name: record.name.clone(),
        tiers: record.tiers.as_ref().map(|tiers| {
            tiers
                .iter()
                .map(|t| ContextTier {
                    threshold: t.threshold,
                    rates: CustomModelPrice {
                        input: t.input,
                        output: t.output,
                        cache_read: t.cache_read,
                        cache_write: t.cache_write,
                    },
                })
                .collect()
        }),
    }
}

pub(crate) fn price_record(price: ModelPrice) -> PriceRecord {
    PriceRecord {
        input: price.input,
        output: price.output,
        cache_read: price.cache_read,
        cache_write: price.cache_write,
        name: price.name,
        tiers: price.tiers.map(|tiers| {
            tiers
                .into_iter()
                .map(|t| RateRecord {
                    threshold: t.threshold,
                    input: t.rates.input,
                    output: t.rates.output,
                    cache_read: t.rates.cache_read,
                    cache_write: t.rates.cache_write,
                })
                .collect()
        }),
    }
}

/// One price table, kept on this side so a loop asks it by name only.
/// A model and the vendor it was asked about.
type Asked = (String, Option<String>);

#[derive(uniffi::Object)]
pub struct PriceBook {
    pub(crate) table: pulse_engine::PriceTable,
    resolved: Mutex<HashMap<Asked, Option<ModelPrice>>>,
    folded: Mutex<Option<HashMap<String, ModelPrice>>>,
}

#[derive(uniffi::Record)]
pub struct DefaultPriceRecord {
    pub price: PriceRecord,
    pub maker_page: bool,
}

#[uniffi::export]
impl PriceBook {
    #[uniffi::constructor]
    pub fn new(entries: HashMap<String, PriceRecord>) -> Arc<Self> {
        Arc::new(Self {
            table: entries
                .iter()
                .map(|(id, p)| (id.clone(), price(p)))
                .collect(),
            resolved: Mutex::default(),
            folded: Mutex::default(),
        })
    }

    pub fn price(&self, model: String, vendor: Option<String>) -> Option<PriceRecord> {
        if let Some(listed) = self.table.get(&model) {
            return Some(price_record(listed.clone()));
        }
        let key = (model, vendor);
        if let Ok(resolved) = self.resolved.lock()
            && let Some(known) = resolved.get(&key)
        {
            return known.clone().map(price_record);
        }
        let answer = self.lookup(&key.0, key.1.as_deref()).map(|(p, _)| p);
        if let Ok(mut resolved) = self.resolved.lock() {
            resolved.insert(key, answer.clone());
        }
        answer.map(price_record)
    }

    pub fn default_price(
        &self,
        model: String,
        vendor: Option<String>,
    ) -> Option<DefaultPriceRecord> {
        self.lookup(&model, vendor.as_deref())
            .map(|(p, maker_page)| DefaultPriceRecord {
                price: price_record(p),
                maker_page,
            })
    }
}

impl PriceBook {
    /// `ModelPriceLookup::default_price` without rebuilding its case-folded
    /// index for every name.
    fn lookup(&self, model: &str, vendor: Option<&str>) -> Option<(ModelPrice, bool)> {
        use pulse_engine::prices::DefaultSource;
        // The maker's-page fallback and the exact and vendor rules live in
        // the engine; only a case-folded spelling needs the index.
        let mut index = self.folded.lock().ok()?;
        let folded = index.get_or_insert_with(|| {
            let mut index = HashMap::new();
            for (id, p) in &self.table {
                index.entry(id.to_lowercase()).or_insert_with(|| p.clone());
            }
            index
        });
        let ids: Vec<String> = std::iter::once(model.to_owned())
            .chain(pulse_engine::prices::aliases(model))
            .collect();
        let found = |id: &str| {
            self.table
                .get(id)
                .or_else(|| folded.get(&id.to_lowercase()))
        };
        if let Some(p) = ids.iter().find_map(|id| found(id)) {
            return Some((p.clone(), false));
        }
        // Nothing public matched: a table of these names alone gives the
        // engine's vendor and maker's-page answers without the whole index.
        let mut narrow = pulse_engine::PriceTable::new();
        if let Some(vendor) = vendor {
            for id in &ids {
                let key = format!("{vendor}|{id}");
                if let Some(p) = self.table.get(&key) {
                    narrow.insert(key, p.clone());
                }
            }
            let key = format!("{vendor}|{model}");
            if let Some(p) = found(&key) {
                narrow.insert(key, p.clone());
            }
        }
        // A gateway's route comes off here rather than in the engine, whose
        // narrow table has no rate for the bare name. No maker's page lists a
        // name with a slash, so nothing is passed over.
        if narrow.is_empty()
            && let Some((_, bare)) = model.rsplit_once('/')
        {
            drop(index);
            return (!bare.is_empty())
                .then(|| self.lookup(bare, vendor))
                .flatten();
        }
        ModelPriceLookup::new(&narrow)
            .default_price(model, vendor)
            .map(|(p, source)| (p, source == DefaultSource::MakerPage))
    }
}

#[uniffi::export]
pub fn price_table(bytes: Vec<u8>) -> Option<HashMap<String, PriceRecord>> {
    let table = ModelPrices::table(&serde_json::from_slice(&bytes).ok()?)?;
    Some(
        table
            .into_iter()
            .map(|(id, p)| (id, price_record(p)))
            .collect(),
    )
}

#[derive(uniffi::Record)]
pub struct BandRecord {
    pub band: i64,
    pub input: i64,
    pub cache_write: i64,
    pub cache_read: i64,
    pub output: i64,
    pub cache_write_1h: i64,
}

#[derive(uniffi::Record)]
pub struct TallyRecord {
    pub input: i64,
    pub cache_write: i64,
    pub cache_read: i64,
    pub output: i64,
    pub cache_write_1h: i64,
    pub replies_without_cache_fields: i64,
    pub bands: Vec<BandRecord>,
}

pub(crate) fn tally(record: &TallyRecord) -> TokenTally {
    TokenTally {
        input: record.input,
        cache_write: record.cache_write,
        cache_read: record.cache_read,
        output: record.output,
        cache_write1h: record.cache_write_1h,
        replies_without_cache_fields: record.replies_without_cache_fields,
        context_bands: record
            .bands
            .iter()
            .map(|b| {
                (
                    b.band,
                    TokenTally {
                        input: b.input,
                        cache_write: b.cache_write,
                        cache_read: b.cache_read,
                        output: b.output,
                        cache_write1h: b.cache_write_1h,
                        ..TokenTally::default()
                    },
                )
            })
            .collect(),
    }
}

#[derive(uniffi::Record)]
pub struct CostRecord {
    pub input: f64,
    pub cache_write: f64,
    pub cache_read: f64,
    pub output: f64,
}

#[uniffi::export]
pub fn cost_breakdown(record: TallyRecord, rates: PriceRecord) -> CostRecord {
    let cost = tally(&record).cost_breakdown(&price(&rates));
    CostRecord {
        input: cost.input,
        cache_write: cost.cache_write,
        cache_read: cost.cache_read,
        output: cost.output,
    }
}

// MARK: - Money

fn money(currency: &str, rates: HashMap<String, f64>, manual: HashMap<String, f64>) -> Money {
    use pulse_engine::money::DisplayCurrency;
    Money {
        currency: match currency {
            "CNY" => DisplayCurrency::Cny,
            "HKD" => DisplayCurrency::Hkd,
            "TWD" => DisplayCurrency::Twd,
            "JPY" => DisplayCurrency::Jpy,
            "KRW" => DisplayCurrency::Krw,
            "RUB" => DisplayCurrency::Rub,
            _ => DisplayCurrency::Usd,
        },
        rates: rates.into_iter().collect(),
        manual: manual.into_iter().collect(),
    }
}

#[derive(uniffi::Record)]
pub struct ConvertedRecord {
    pub amount: f64,
    pub code: String,
}

#[uniffi::export]
pub fn money_rate(
    code: String,
    rates: HashMap<String, f64>,
    manual: HashMap<String, f64>,
) -> Option<f64> {
    money("USD", rates, manual).rate(&code)
}

#[uniffi::export]
pub fn money_converted(
    usd: f64,
    currency: String,
    rates: HashMap<String, f64>,
    manual: HashMap<String, f64>,
) -> ConvertedRecord {
    let (amount, code) = money(&currency, rates, manual).converted(usd);
    ConvertedRecord {
        amount,
        code: code.to_owned(),
    }
}

#[derive(uniffi::Record)]
pub struct RatesRecord {
    pub updated_at: f64,
    pub next_update_at: f64,
    pub fetched_at: f64,
    pub rates: HashMap<String, f64>,
}

#[uniffi::export]
pub fn exchange_rates(bytes: Vec<u8>, fetched_at: f64) -> Option<RatesRecord> {
    let stored = ExchangeRates::parse(&bytes, instant(fetched_at)?)?;
    Some(RatesRecord {
        updated_at: reference(stored.updated_at),
        next_update_at: reference(stored.next_update_at),
        fetched_at,
        rates: stored.rates.into_iter().collect(),
    })
}

/// Swift asks at least an hour after the last fetch, to the fraction.
#[uniffi::export]
pub fn exchange_due(next_update_at: f64, fetched_at: f64, now: f64) -> bool {
    now >= next_update_at && now - fetched_at >= 3600.0
}

// MARK: - Extensions

/// A program's printed report as an encoded reading. Nil hands it to Swift:
/// the report is not JSON, or writes a date in a form only Foundation reads.
#[uniffi::export]
pub fn extension_reading(bytes: Vec<u8>, account: String, now: f64) -> Option<Vec<u8>> {
    let account = account.parse().ok()?;
    if !pulse_engine::pulse_extension::reads_like_foundation(&bytes) {
        return None;
    }
    let usage = pulse_engine::pulse_extension::reading(&bytes, account, instant(now)?);
    pulse_engine::usage_cache::encode_reading(&usage)
}

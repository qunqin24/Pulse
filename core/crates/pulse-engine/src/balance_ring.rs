//! A ring for an account that reports money and no allowance.
use crate::{
    AccountKey, BalanceDenominator, Estimate, Instant, Kind, ProviderId, ProviderUsage, State,
    UsageWindow,
};
use pulse_platform::Storage;
use pulse_providers::{BalanceBasis, DeepSeekBaseline, DeepSeekMark};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Non-DeepSeek accounts keep their marks here, keyed `account.id|currency`.
pub const BALANCE_BASELINE_FILE: &str = "balance-baseline.json";
/// DeepSeek's primary account keeps its original currency-only marks here.
pub const DEEPSEEK_BASELINE_FILE: &str = "deepseek-baseline.json";

pub struct BalanceRing;

impl BalanceRing {
    pub fn window(
        balance: f64,
        currency: &str,
        basis: BalanceBasis,
        budget: Option<f64>,
        peak: f64,
        is_exhausted: bool,
    ) -> Option<UsageWindow> {
        let measured: Option<(f64, Estimate, f64)> = match basis {
            BalanceBasis::BalanceOnly => None,
            BalanceBasis::SinceTopUp => DeepSeekBaseline::used_fraction(balance, peak)
                .map(|f| (f, Estimate::SinceTopUp, peak)),
            BalanceBasis::Budget => budget.and_then(|budget| {
                if budget.is_finite() && budget > 0. {
                    let raw = (budget - balance) / budget;
                    Some((raw.clamp(0., 1.), Estimate::YourBudget, budget))
                } else {
                    None
                }
            }),
        };
        let (fraction, estimate, denominator) = measured?;
        let mut window = UsageWindow::new("balance", Kind::Balance, fraction, 30 * 86_400, None);
        window.reports_length = false;
        window.estimate = Some(estimate);
        window.is_exhausted = is_exhausted;
        window.balance_denominator = Some(BalanceDenominator {
            amount: denominator,
            currency: currency.to_owned(),
        });
        Some(window)
    }

    pub fn applying(
        basis: BalanceBasis,
        budget: Option<f64>,
        usage: &ProviderUsage,
        baselines: &mut BalanceBaselines,
        now: Instant,
    ) -> ProviderUsage {
        if usage.state != State::Live
            || !usage.windows.is_empty()
            || usage.credit_remaining.is_none()
        {
            return usage.clone();
        }
        let Some(money) = &usage.credit_remaining else {
            return usage.clone();
        };
        let mark = baselines.advance(&usage.account, &money.currency, money.amount, now);
        let Some(window) = Self::window(
            money.amount,
            &money.currency,
            basis,
            budget,
            mark.peak,
            usage.balance_exhausted,
        ) else {
            return usage.clone();
        };
        let mut ringed = usage.clone();
        ringed.windows = vec![window];
        ringed
    }
}

/// Swift `DeepSeekBaseline.Mark` on disk: `{ "peak": Double, "setAt": Date }`,
/// where Foundation's default Codable date is seconds since its 2001 epoch.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredMark {
    peak: f64,
    #[serde(rename = "setAt", with = "crate::swift_date")]
    set_at: Instant,
}

impl From<StoredMark> for DeepSeekMark {
    fn from(stored: StoredMark) -> Self {
        Self {
            peak: stored.peak,
            set_at: stored.set_at,
        }
    }
}

impl From<&DeepSeekMark> for StoredMark {
    fn from(mark: &DeepSeekMark) -> Self {
        Self {
            peak: mark.peak,
            set_at: mark.set_at,
        }
    }
}

/// The watched peaks behind "since top-up", one mark per account and currency.
///
/// A storage-backed instance reads both Swift files on construction and writes
/// the affected file whenever a mark moves or is forgotten. An in-memory
/// instance (`new`) keeps the same rules without touching storage.
#[derive(Clone, Default)]
pub struct BalanceBaselines {
    /// All current marks, with DeepSeek's currency keys alongside the other
    /// accounts' `account.id|currency` keys.
    pub marks: BTreeMap<String, DeepSeekMark>,
    storage: Option<Arc<dyn Storage>>,
}

impl std::fmt::Debug for BalanceBaselines {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BalanceBaselines")
            .field("marks", &self.marks)
            .finish()
    }
}

impl BalanceBaselines {
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads `deepseek-baseline.json` and `balance-baseline.json` through the
    /// platform storage and persists subsequent advances and removals.
    pub fn with_storage(storage: Arc<dyn Storage>) -> Self {
        let marks = Self::load_marks(storage.as_ref());
        Self {
            marks,
            storage: Some(storage),
        }
    }

    pub fn load(storage: Arc<dyn Storage>) -> Self {
        Self::with_storage(storage)
    }

    fn key(account: &AccountKey, currency: &str) -> String {
        if account == &AccountKey::primary(ProviderId::DeepSeek) {
            currency.to_owned()
        } else {
            format!("{}|{}", account.id(), currency)
        }
    }

    fn is_deepseek_file_key(key: &str) -> bool {
        !key.contains('|')
    }

    fn decode_marks(bytes: Option<Vec<u8>>) -> BTreeMap<String, DeepSeekMark> {
        bytes
            .and_then(|bytes| serde_json::from_slice::<BTreeMap<String, StoredMark>>(&bytes).ok())
            .map(|stored| {
                stored
                    .into_iter()
                    .map(|(key, mark)| (key, DeepSeekMark::from(mark)))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn load_marks(storage: &dyn Storage) -> BTreeMap<String, DeepSeekMark> {
        let mut marks = Self::decode_marks(storage.load(BALANCE_BASELINE_FILE));
        marks.extend(Self::decode_marks(storage.load(DEEPSEEK_BASELINE_FILE)));
        marks
    }

    fn encode_file(marks: &BTreeMap<String, DeepSeekMark>, deepseek: bool) -> Option<Vec<u8>> {
        let stored: BTreeMap<String, StoredMark> = marks
            .iter()
            .filter(|(key, _)| Self::is_deepseek_file_key(key) == deepseek)
            .map(|(key, mark)| (key.clone(), StoredMark::from(mark)))
            .collect();
        serde_json::to_vec(&stored).ok()
    }

    fn persist_file(&self, storage: &dyn Storage, deepseek: bool) -> bool {
        let name = if deepseek {
            DEEPSEEK_BASELINE_FILE
        } else {
            BALANCE_BASELINE_FILE
        };
        Self::encode_file(&self.marks, deepseek)
            .is_some_and(|bytes| storage.save(name, Some(bytes)))
    }

    pub fn advance(
        &mut self,
        account: &AccountKey,
        currency: &str,
        balance: f64,
        at: Instant,
    ) -> DeepSeekMark {
        let key = Self::key(account, currency);
        let mark = DeepSeekBaseline::advanced(self.marks.get(&key).cloned(), balance, at);
        if self.marks.get(&key) != Some(&mark) {
            self.marks.insert(key, mark.clone());
            if let Some(storage) = &self.storage {
                let deepseek = account == &AccountKey::primary(ProviderId::DeepSeek);
                self.persist_file(storage.as_ref(), deepseek);
            }
        }
        mark
    }

    pub fn forget(&mut self, account: &AccountKey) {
        let before = self.marks.len();
        if account == &AccountKey::primary(ProviderId::DeepSeek) {
            self.marks.retain(|key, _| !Self::is_deepseek_file_key(key));
            if self.marks.len() != before {
                if let Some(storage) = &self.storage {
                    self.persist_file(storage.as_ref(), true);
                }
            }
            return;
        }
        let prefix = format!("{}|", account.id());
        self.marks.retain(|key, _| !key.starts_with(&prefix));
        if self.marks.len() != before {
            if let Some(storage) = &self.storage {
                self.persist_file(storage.as_ref(), false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CreditAmount, ProviderUsage};
    use pulse_platform::replay::MemoryStorage;
    use serde_json::Value;
    use std::sync::Arc;

    // BalanceRingTests and BalanceRingSpentTests, original expectations.
    fn start() -> Instant {
        Instant::from_timestamp(1_800_000_000, 0).unwrap()
    }

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::Moonshot)
    }

    fn balance(amount: f64, currency: &str) -> ProviderUsage {
        let mut usage = ProviderUsage::new(account(), State::Live, Some(start()));
        usage.credit_remaining = Some(CreditAmount {
            amount,
            currency: currency.into(),
        });
        usage
    }

    // BalanceRingTests.sinceTopUp
    #[test]
    fn since_top_up() {
        let mut baselines = BalanceBaselines::new();
        let first = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(100., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(first.windows.first().unwrap().used_fraction, 0.);
        assert_eq!(
            first.windows.first().unwrap().estimate,
            Some(Estimate::SinceTopUp)
        );
        assert!(!first.windows.first().unwrap().reports_length);
        let spent = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(25., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(spent.windows.first().unwrap().used_fraction, 0.75);
        let topped = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(200., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(topped.windows.first().unwrap().used_fraction, 0.);
    }

    // BalanceRingTests.perCurrency
    #[test]
    fn per_currency() {
        let mut baselines = BalanceBaselines::new();
        let _ = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(1000., "CNY"),
            &mut baselines,
            start(),
        );
        let usd = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(10., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(usd.windows.first().unwrap().used_fraction, 0.);
    }

    // BalanceRingTests.budget
    #[test]
    fn budget() {
        let mut baselines = BalanceBaselines::new();
        let ringed = BalanceRing::applying(
            BalanceBasis::Budget,
            Some(50.),
            &balance(20., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(ringed.windows.first().unwrap().used_fraction, 0.6);
        assert_eq!(
            ringed.windows.first().unwrap().estimate,
            Some(Estimate::YourBudget)
        );
        for missing in [None, Some(0.), Some(-5.), Some(f64::INFINITY)] {
            let out = BalanceRing::applying(
                BalanceBasis::Budget,
                missing,
                &balance(20., "USD"),
                &mut baselines,
                start(),
            );
            assert!(out.windows.is_empty());
        }
    }

    // BalanceRingTests.balanceOnly
    #[test]
    fn balance_only() {
        let mut baselines = BalanceBaselines::new();
        let only = BalanceRing::applying(
            BalanceBasis::BalanceOnly,
            None,
            &balance(80., "USD"),
            &mut baselines,
            start(),
        );
        assert!(only.windows.is_empty());
        let later = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(40., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(later.windows.first().unwrap().used_fraction, 0.5);
    }

    // BalanceRingTests.untouched
    #[test]
    fn untouched() {
        let mut baselines = BalanceBaselines::new();
        let mut limited = balance(10., "USD");
        limited.windows = vec![UsageWindow::new("w", Kind::Monthly, 0.2, 30 * 86_400, None)];
        assert!(
            BalanceRing::applying(
                BalanceBasis::SinceTopUp,
                None,
                &limited,
                &mut baselines,
                start()
            ) == limited
        );
        let failed = ProviderUsage::unavailable(account(), crate::Unavailability::Unreachable);
        assert!(
            BalanceRing::applying(
                BalanceBasis::SinceTopUp,
                None,
                &failed,
                &mut baselines,
                start()
            ) == failed
        );
    }

    // BalanceRingSpentTests.zeroIsNotSpent
    #[test]
    fn zero_is_not_spent() {
        let mut baselines = BalanceBaselines::new();
        for amount in [0., -12.5] {
            let mut usage = ProviderUsage::new(account(), State::Live, None);
            usage.credit_remaining = Some(CreditAmount {
                amount,
                currency: "USD".into(),
            });
            let ringed = BalanceRing::applying(
                BalanceBasis::Budget,
                Some(10.),
                &usage,
                &mut baselines,
                start(),
            );
            let window = ringed.windows.first().unwrap();
            assert_eq!(window.used_fraction, 1.);
            assert!(!window.is_exhausted);
        }
    }

    // BalanceRingTests.perAccountSettings: key separation for DeepSeek marks.
    #[test]
    fn per_account_marks() {
        let mut baselines = BalanceBaselines::new();
        let deepseek = AccountKey::primary(ProviderId::DeepSeek);
        let _ = baselines.advance(&deepseek, "USD", 100., start());
        let other = AccountKey::primary(ProviderId::Moonshot);
        let mark = baselines.advance(&other, "USD", 10., start());
        assert_eq!(mark.peak, 10.);
        baselines.forget(&other);
        assert!(baselines.marks.contains_key("USD"));
        baselines.forget(&deepseek);
        assert!(baselines.marks.is_empty());
    }
    fn test_storage() -> Arc<dyn Storage> {
        Arc::new(MemoryStorage::default())
    }

    fn parse_file(storage: &dyn Storage, name: &str) -> Value {
        let bytes = storage.load(name).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    // BalanceBaselines.swift Storage format: both files round-trip through a
    // fresh instance, as after relaunch, for primary DeepSeek and others.
    #[test]
    fn storage_round_trip_survives_restart() {
        let storage = test_storage();
        let deepseek = AccountKey::primary(ProviderId::DeepSeek);
        let t0 = start();
        let t1 = t0 + chrono::TimeDelta::seconds(300);
        let mut first = BalanceBaselines::load(storage.clone());
        let mark = first.advance(&deepseek, "CNY", 100., t0);
        assert_eq!(mark.peak, 100.);
        assert_eq!(mark.set_at, t0);
        assert!(storage.load(BALANCE_BASELINE_FILE).is_none());
        let deepseek_json = parse_file(storage.as_ref(), DEEPSEEK_BASELINE_FILE);
        let entry = deepseek_json.get("CNY").unwrap();
        assert_eq!(entry.as_object().unwrap().len(), 2);
        assert_eq!(entry["peak"].as_f64(), Some(100.));
        assert_eq!(
            entry["setAt"].as_f64(),
            Some((t0.timestamp() - 978_307_200) as f64)
        );

        let mut second = BalanceBaselines::load(storage.clone());
        assert_eq!(second.marks.get("CNY"), Some(&mark));
        let mut usage = ProviderUsage::new(deepseek.clone(), State::Live, Some(t1));
        usage.credit_remaining = Some(CreditAmount {
            amount: 40.,
            currency: "CNY".into(),
        });
        let ringed = BalanceRing::applying(BalanceBasis::SinceTopUp, None, &usage, &mut second, t1);
        let fraction = ringed.windows.first().unwrap().used_fraction;
        assert!((fraction - 0.6).abs() < 1e-9);
        assert_eq!(second.marks.get("CNY").unwrap().set_at, t0);

        // A top-up moves the peak and writes the new mark.
        let raised = second.advance(&deepseek, "CNY", 150., t1);
        assert_eq!(raised.peak, 150.);
        assert_eq!(raised.set_at, t1);
        let third = BalanceBaselines::load(storage.clone());
        assert_eq!(third.marks.get("CNY"), Some(&raised));
        let stored = parse_file(storage.as_ref(), DEEPSEEK_BASELINE_FILE);
        assert_eq!(
            stored["CNY"]["setAt"].as_f64(),
            Some((t1.timestamp() - 978_307_200) as f64)
        );

        // Other accounts live in balance-baseline.json under account|currency.
        let moonshot = AccountKey::primary(ProviderId::Moonshot);
        let mut fourth = third;
        fourth.advance(&moonshot, "USD", 80., t0);
        assert!(storage.load(BALANCE_BASELINE_FILE).is_some());
        let shared = parse_file(storage.as_ref(), BALANCE_BASELINE_FILE);
        assert!(shared.get("moonshot|USD").is_some());
        assert!(shared.get("CNY").is_none());
        let fifth = BalanceBaselines::load(storage.clone());
        assert_eq!(fifth.marks.get("moonshot|USD").unwrap().peak, 80.);
        assert_eq!(fifth.marks.get("CNY").unwrap().peak, 150.);
    }

    // Swift's JSON [String: DeepSeekBaseline.Mark] uses `peak` and `setAt`
    // seconds since 2001, and routes primary DeepSeek versus other accounts.
    #[test]
    fn swift_format_and_account_isolation() {
        let storage = test_storage();
        let deepseek_json =
            br#"{"CNY":{"peak":100,"setAt":821692800},"USD":{"peak":12.5,"setAt":821692800.5}}"#;
        let shared_json = br#"{"moonshot|USD":{"peak":80,"setAt":821692800},"codex|CNY":{"peak":50,"setAt":821692800},"codex#work|USD":{"peak":70,"setAt":821692800}}"#;
        storage.save(DEEPSEEK_BASELINE_FILE, Some(deepseek_json.to_vec()));
        storage.save(BALANCE_BASELINE_FILE, Some(shared_json.to_vec()));
        let mut baselines = BalanceBaselines::load(storage.clone());
        let cny = baselines.marks.get("CNY").unwrap();
        assert_eq!(cny.peak, 100.);
        assert_eq!(cny.set_at.timestamp(), 1_800_000_000);
        let usd = baselines.marks.get("USD").unwrap();
        assert_eq!(usd.set_at.timestamp_subsec_nanos(), 500_000_000);
        assert_eq!(baselines.marks.len(), 5);
        assert_eq!(baselines.marks.get("codex#work|USD").unwrap().peak, 70.);

        let deepseek = AccountKey::primary(ProviderId::DeepSeek);
        let deepseek_work = AccountKey {
            provider: ProviderId::DeepSeek,
            slot: "work".into(),
        };
        let moonshot = AccountKey::primary(ProviderId::Moonshot);
        let codex = AccountKey::primary(ProviderId::Codex);
        let t1 = start() + chrono::TimeDelta::seconds(60);

        baselines.advance(&deepseek, "USD", 20., t1);
        assert_eq!(baselines.marks.get("USD").unwrap().peak, 20.);
        assert_eq!(
            storage.load(BALANCE_BASELINE_FILE),
            Some(shared_json.to_vec())
        );
        let deepseek_file = parse_file(storage.as_ref(), DEEPSEEK_BASELINE_FILE);
        assert_eq!(deepseek_file["USD"]["peak"].as_f64(), Some(20.));
        assert_eq!(
            deepseek_file["USD"]["setAt"].as_f64(),
            Some((t1.timestamp() - 978_307_200) as f64)
        );
        assert_eq!(deepseek_file["CNY"]["peak"].as_f64(), Some(100.));

        // An added DeepSeek account is not the primary one: its key is
        // account-scoped and goes to the shared file.
        baselines.advance(&deepseek_work, "USD", 40., t1);
        let shared = parse_file(storage.as_ref(), BALANCE_BASELINE_FILE);
        assert_eq!(shared["deepSeek#work|USD"]["peak"].as_f64(), Some(40.));
        assert_eq!(shared["moonshot|USD"]["peak"].as_f64(), Some(80.));
        let deepseek_file = parse_file(storage.as_ref(), DEEPSEEK_BASELINE_FILE);
        assert!(deepseek_file.get("deepSeek#work|USD").is_none());
        assert_eq!(baselines.marks.get("USD").unwrap().peak, 20.);

        // Different currencies and accounts keep independent marks.
        baselines.advance(&moonshot, "CNY", 25., t1);
        assert_eq!(baselines.marks.get("moonshot|CNY").unwrap().peak, 25.);
        assert_eq!(baselines.marks.get("CNY").unwrap().peak, 100.);
        assert_eq!(baselines.marks.get("codex|CNY").unwrap().peak, 50.);

        // Forgetting one account leaves other accounts, including a longer
        // slot sharing its prefix, and the DeepSeek file untouched.
        baselines.forget(&codex);
        assert!(!baselines.marks.contains_key("codex|CNY"));
        assert!(baselines.marks.contains_key("codex#work|USD"));
        assert!(baselines.marks.contains_key("CNY"));
        let shared = parse_file(storage.as_ref(), BALANCE_BASELINE_FILE);
        assert!(shared.get("codex|CNY").is_none());
        assert!(shared.get("codex#work|USD").is_some());

        baselines.forget(&deepseek_work);
        assert!(!baselines.marks.contains_key("deepSeek#work|USD"));
        assert!(baselines.marks.contains_key("moonshot|CNY"));
        assert_eq!(
            parse_file(storage.as_ref(), DEEPSEEK_BASELINE_FILE)["CNY"]["peak"].as_f64(),
            Some(100.)
        );

        baselines.forget(&moonshot);
        assert!(!baselines.marks.contains_key("moonshot|USD"));
        assert!(!baselines.marks.contains_key("moonshot|CNY"));
        assert!(baselines.marks.contains_key("codex#work|USD"));

        baselines.forget(&deepseek);
        assert!(!baselines.marks.contains_key("CNY"));
        assert!(!baselines.marks.contains_key("USD"));
        assert!(baselines.marks.contains_key("codex#work|USD"));
        let deepseek_file = parse_file(storage.as_ref(), DEEPSEEK_BASELINE_FILE);
        assert_eq!(deepseek_file, serde_json::json!({}));
        let reloaded = BalanceBaselines::load(storage.clone());
        assert_eq!(reloaded.marks.len(), 1);
        assert!(reloaded.marks.contains_key("codex#work|USD"));
        // Forgetting again is idempotent.
        let before = storage.load(BALANCE_BASELINE_FILE);
        let mut again = reloaded;
        again.forget(&deepseek);
        assert_eq!(storage.load(BALANCE_BASELINE_FILE), before);
    }

    // Missing fields fail Swift's whole-file decode, and malformed JSON loads
    // as empty; unknown extra fields still decode.
    #[test]
    fn missing_fields_and_corrupt_files() {
        let storage = test_storage();
        let shared_ok = br#"{"moonshot|USD":{"peak":80,"setAt":821692800}}"#;
        storage.save(
            DEEPSEEK_BASELINE_FILE,
            Some(br#"{"CNY":{"peak":100}}"#.to_vec()),
        );
        storage.save(BALANCE_BASELINE_FILE, Some(shared_ok.to_vec()));
        let baselines = BalanceBaselines::load(storage.clone());
        assert!(!baselines.marks.contains_key("CNY"));
        assert_eq!(baselines.marks.get("moonshot|USD").unwrap().peak, 80.);

        let storage = test_storage();
        storage.save(
            BALANCE_BASELINE_FILE,
            Some(br#"{"moonshot|USD":{"setAt":821692800}}"#.to_vec()),
        );
        storage.save(
            DEEPSEEK_BASELINE_FILE,
            Some(br#"{"CNY":{"peak":100,"setAt":821692800}}"#.to_vec()),
        );
        let baselines = BalanceBaselines::load(storage.clone());
        assert!(!baselines.marks.contains_key("moonshot|USD"));
        assert!(baselines.marks.contains_key("CNY"));

        let storage = test_storage();
        storage.save(DEEPSEEK_BASELINE_FILE, Some(b"not json".to_vec()));
        storage.save(BALANCE_BASELINE_FILE, Some(vec![0xff, 0xfe]));
        let mut baselines = BalanceBaselines::load(storage.clone());
        assert!(baselines.marks.is_empty());
        // The next accepted balance overwrites the corrupt file.
        let deepseek = AccountKey::primary(ProviderId::DeepSeek);
        baselines.advance(&deepseek, "CNY", 30., start());
        let reloaded = BalanceBaselines::load(storage.clone());
        assert_eq!(reloaded.marks.get("CNY").unwrap().peak, 30.);

        // Unknown fields are ignored as JSONDecoder does.
        let storage = test_storage();
        storage.save(
            DEEPSEEK_BASELINE_FILE,
            Some(br#"{"CNY":{"peak":100,"setAt":821692800,"extra":true}}"#.to_vec()),
        );
        let baselines = BalanceBaselines::load(storage);
        assert_eq!(baselines.marks.get("CNY").unwrap().peak, 100.);
    }
}

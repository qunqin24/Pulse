//! Sample accounts, so the window can be seen without any login. Nothing is
//! read, sent or saved.
use crate::backend::Backend;
use chrono::TimeDelta;
use pulse_engine::usage_store::BoxFetch;
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageWindow,
};
use pulse_native::settings::{Account, Settings};
use pulse_platform::{Clock, Storage, replay::MemoryStorage, system::SystemClock};
use pulse_providers::{Site, registry};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

const SHOWN: [ProviderId; 5] = [
    ProviderId::Codex,
    ProviderId::ClaudeCode,
    ProviderId::KimiCode,
    ProviderId::DeepSeek,
    ProviderId::Zai,
];

pub struct Demo {
    settings: Mutex<Settings>,
    keys: Mutex<BTreeSet<String>>,
    storage: Arc<MemoryStorage>,
}

fn locked<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Demo {
    pub fn new() -> Self {
        let mut settings = Settings::default();
        for provider in SHOWN {
            settings.entry(&AccountKey::primary(provider)).enabled = true;
        }
        Self {
            settings: Mutex::new(settings),
            keys: Mutex::new(BTreeSet::from([
                AccountKey::primary(ProviderId::KimiCode).id(),
                AccountKey::primary(ProviderId::DeepSeek).id(),
            ])),
            storage: Arc::default(),
        }
    }
}

fn sample(account: AccountKey, has_key: bool, now: Instant) -> ProviderUsage {
    let provider = account.provider;
    let window = |id: &str, kind, used, seconds, reset: TimeDelta| {
        UsageWindow::new(id, kind, used, seconds, Some(now + reset))
    };
    let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(now));
    match provider {
        ProviderId::Codex => {
            usage.plan = Some("Plus".into());
            usage.windows = vec![
                window("five", Kind::FiveHour, 0.86, 18_000, TimeDelta::minutes(95)),
                window("week", Kind::Weekly, 0.41, 604_800, TimeDelta::days(3)),
            ];
        }
        ProviderId::ClaudeCode => {
            usage.plan = Some("Max".into());
            let mut scoped = window("opus", Kind::Weekly, 1., 604_800, TimeDelta::days(5));
            scoped.scope = Some("Opus".into());
            usage.windows = vec![
                window(
                    "five",
                    Kind::FiveHour,
                    0.12,
                    18_000,
                    TimeDelta::minutes(200),
                ),
                window("week", Kind::Weekly, 0.63, 604_800, TimeDelta::days(5)),
                scoped,
            ];
        }
        ProviderId::KimiCode => {
            usage.windows = vec![window(
                "week",
                Kind::Weekly,
                0.27,
                604_800,
                TimeDelta::days(2),
            )];
        }
        ProviderId::DeepSeek if has_key => {
            usage.credit_remaining = Some(CreditAmount {
                amount: 42.5,
                currency: "CNY".into(),
            });
            usage.has_balance = true;
        }
        _ => return ProviderUsage::unavailable(account, Unavailability::ApiKeyMissing),
    }
    usage
}

impl Backend for Demo {
    fn settings(&self) -> Settings {
        locked(&self.settings).clone()
    }
    fn notice(&self) -> Option<&'static str> {
        Some("Sample data")
    }
    fn change(&self, account: &AccountKey, change: &dyn Fn(&mut Account)) -> bool {
        change(locked(&self.settings).entry(account));
        true
    }
    fn site(&self, account: &AccountKey) -> Option<&'static Site> {
        let chosen = self.settings().account(account)?.site.clone();
        let sites = registry::lookup(account.provider)?.meta().sites;
        sites
            .iter()
            .find(|site| Some(site.id) == chosen.as_deref())
            .or(sites.first())
    }
    fn has_key(&self, account: &AccountKey) -> bool {
        locked(&self.keys).contains(&account.id())
    }
    fn set_key(&self, account: &AccountKey, key: Option<&str>) -> bool {
        let mut keys = locked(&self.keys);
        if key.is_some_and(|key| !key.trim().is_empty()) {
            keys.insert(account.id());
        } else {
            keys.remove(&account.id());
        }
        true
    }
    fn is_detected(&self, provider: ProviderId) -> bool {
        matches!(provider, ProviderId::Codex | ProviderId::ClaudeCode)
    }
    fn storage(&self) -> Arc<dyn Storage> {
        self.storage.clone()
    }
    fn clock(&self) -> Arc<dyn Clock> {
        Arc::new(SystemClock)
    }
    fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch {
        Box::pin(async move {
            let has_key = self.has_key(&account);
            sample(account, has_key, chrono::Utc::now())
        })
    }
}

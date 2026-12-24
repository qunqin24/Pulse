//! Sample accounts, so the window can be seen without any login. Nothing is
//! read, sent or saved.
use crate::{
    backend::{Backend, Read, SignIn},
    card_parts::Part,
    demo_insight,
    updates::{self, Release, Unanswered},
};
use chrono::TimeDelta;
use pulse_engine::{
    ModelPrices,
    outage_memory::{Component, ServiceState},
    prompt_cache::{HOUR, Lapse, PromptCache, Session},
    response_log::Failure,
    service_history::Service,
    service_status::{Feed, Source},
    usage_ledger::{LedgerCalendar, LedgerOrigin, UsageLedger},
    usage_store::{
        BoxCredit, BoxFetch, CodexResetCredit, CodexResetCredits, CodexResetCreditsReading,
    },
};
use pulse_host::browsers::{Browser, Installed, Outcome};
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageWindow,
};
use pulse_native::{
    logins::{Front, Pages, Prompt, signs_in_here},
    settings::{Account, Settings},
};
use pulse_platform::{
    Clock, Files, Paths, Storage,
    replay::{FixedPaths, MemoryStorage},
    system::SystemClock,
};
use pulse_providers::{
    Site,
    browser_sessions::{self, session},
    registry,
};
use pulse_spend::{AgentUsageRecord, TokenTally};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

const SHOWN: [ProviderId; 5] = [
    ProviderId::Codex,
    ProviderId::ClaudeCode,
    ProviderId::KimiCode,
    ProviderId::DeepSeek,
    ProviderId::Zai,
];

/// A second Codex account, as if Pulse had signed in to it.
fn added() -> AccountKey {
    AccountKey {
        provider: ProviderId::Codex,
        slot: "sample".into(),
    }
}

pub struct Demo {
    settings: Mutex<Settings>,
    keys: Mutex<BTreeSet<String>>,
    storage: Arc<MemoryStorage>,
    /// The limits run from here, so that each keeps its reset time from one
    /// reading to the next, as a real one does.
    began: Instant,
    /// How long a reading takes.
    pause: Duration,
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
        let storage = Arc::<MemoryStorage>::default();
        updates::keep_sample(storage.as_ref(), chrono::Utc::now());
        let second = settings.entry(&added());
        second.enabled = true;
        second.label = "Work".into();
        second.ring_colour = Some("#B380FF".into());
        settings.shortcuts.open_settings = Some("80:3".into());
        // Those that start switched off are shown too.
        for provider in [ProviderId::Codex, ProviderId::ClaudeCode] {
            let account = AccountKey::primary(provider);
            settings.entry(&account).card_parts = Some(
                Part::ALL
                    .into_iter()
                    .filter(|part| part.suits(&account))
                    .map(|part| part.raw().to_owned())
                    .collect(),
            );
        }
        let began = chrono::Utc::now();
        let readings: Vec<ProviderUsage> = SHOWN
            .into_iter()
            .map(AccountKey::primary)
            .chain([added()])
            .map(|account| sample(account, true, began, began))
            .collect();
        storage.save(
            "quota-history.json",
            demo_insight::history(&readings, began),
        );
        Self {
            settings: Mutex::new(settings),
            keys: Mutex::new(BTreeSet::from([
                AccountKey::primary(ProviderId::KimiCode).id(),
                AccountKey::primary(ProviderId::DeepSeek).id(),
                added().id(),
            ])),
            storage,
            began,
            pause: Duration::ZERO,
        }
    }

    /// For a person to look at: a reading takes long enough to be seen.
    /// One more account has its session from a browser.
    pub fn at_a_natural_pace() -> Self {
        let demo = Self::new();
        let browser = AccountKey::primary(ProviderId::OllamaCloud);
        demo.change(&browser, &|entry| entry.enabled = true);
        demo.set_key(&browser, Some("sample"));
        Self {
            pause: Duration::from_millis(600),
            ..demo
        }
    }
}

/// The next time a limit resets that did so first at `first`.
fn next_reset(first: Instant, seconds: i64, now: Instant) -> Instant {
    let gone = (now - first).num_seconds();
    if gone < 0 {
        first
    } else {
        first + TimeDelta::seconds((gone / seconds + 1) * seconds)
    }
}

fn sample(account: AccountKey, has_key: bool, began: Instant, now: Instant) -> ProviderUsage {
    let provider = account.provider;
    let window = |id: &str, kind, used, seconds, reset: TimeDelta| {
        let at = next_reset(began + reset, seconds, now);
        UsageWindow::new(id, kind, used, seconds, Some(at))
    };
    let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(now));
    match provider {
        _ if !has_key && signs_in_here(&account) => {
            return ProviderUsage::unavailable(account, Unavailability::SignedOut);
        }
        ProviderId::Codex if !account.is_primary() => {
            usage.plan = Some("Pro".into());
            usage.windows = vec![
                window(
                    "five",
                    Kind::FiveHour,
                    0.34,
                    18_000,
                    TimeDelta::minutes(140),
                ),
                window("week", Kind::Weekly, 0.58, 604_800, TimeDelta::days(4)),
            ];
        }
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
            usage.product_share = demo_insight::product_share(now);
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
        ProviderId::OllamaCloud if has_key => {
            usage.plan = Some("Pro".into());
            usage.windows = vec![
                window(
                    "five",
                    Kind::FiveHour,
                    0.18,
                    18_000,
                    TimeDelta::minutes(170),
                ),
                window("week", Kind::Weekly, 0.35, 604_800, TimeDelta::days(6)),
            ];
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

/// A month of work, a few busy days among quiet ones.
pub fn ledger(provider: ProviderId, now: Instant) -> UsageLedger {
    const BUSY: [i64; 31] = [
        4, 1, 3, 4, 3, 0, 0, 12, 3, 5, 0, 1, 0, 0, 3, 1, 6, 0, 0, 0, 0, 2, 1, 0, 3, 5, 2, 4, 6, 7,
        5,
    ];
    let model = match provider {
        ProviderId::ClaudeCode => "claude-opus-5-5",
        ProviderId::Codex => "gpt-5.6",
        _ => return UsageLedger::empty(),
    };
    let prices = ModelPrices::table(&serde_json::json!({
        "anthropic": {"models": {"claude-opus-5-5": {"name": "Claude Opus 5.5",
            "cost": {"input": 5, "output": 25, "cache_read": 0.5, "cache_write": 6.25}}}},
        "openai": {"models": {"gpt-5.6": {"name": "GPT-5.6",
            "cost": {"input": 2, "output": 12, "cache_read": 0.2}}}},
    }))
    .unwrap_or_default();
    let mut records = Vec::new();
    for (ago, busy) in (0..).zip(BUSY.iter().rev()) {
        // Three stretches a day, the last of today's just now.
        for stretch in 0..3 {
            let count = busy * 70_000;
            records.push(AgentUsageRecord {
                timestamp: now - TimeDelta::days(ago) - TimeDelta::minutes(stretch * 50),
                model: model.into(),
                tally: TokenTally {
                    input: count / 10,
                    cache_write: count / 2,
                    cache_read: count * 60,
                    output: count / 5,
                    ..TokenTally::default()
                },
                ..AgentUsageRecord::default()
            });
        }
    }
    pulse_spend::ledger::build(
        &records,
        &prices,
        "sample",
        None,
        LedgerCalendar::from_clock(&SystemClock),
        LedgerOrigin::LocalTranscripts,
    )
}

/// A session of Claude Code that has just been written to, whenever it is
/// looked at, so that its ring shows it at work.
struct AtWork;

impl Files for AtWork {
    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        path.ends_with("sample.jsonl")
            .then(|| br#"{"type": "user", "message": {"content": "sample"}}"#.to_vec())
    }
    fn list(&self, path: &Path) -> Vec<PathBuf> {
        if path.ends_with(".claude/projects") {
            vec![path.join("sample.jsonl")]
        } else {
            Vec::new()
        }
    }
    fn exists(&self, _: &Path) -> bool {
        true
    }
    fn modified(&self, path: &Path) -> Option<Instant> {
        path.ends_with("sample.jsonl").then(chrono::Utc::now)
    }
}

impl Backend for Demo {
    fn agent_files(&self) -> Option<(Arc<dyn Files>, Arc<dyn Paths>)> {
        let home = FixedPaths {
            home: "/sample".into(),
            data: "/sample".into(),
            configs: BTreeMap::new(),
        };
        Some((Arc::new(AtWork), Arc::new(home)))
    }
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
    fn choose(&self, change: &dyn Fn(&mut Settings)) -> bool {
        change(&mut locked(&self.settings));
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
    fn is_signed_in(&self, account: &AccountKey) -> bool {
        self.has_key(account)
    }
    /// Shows a made-up code, and waits until it is cancelled.
    fn sign_in(self: Arc<Self>, provider: ProviderId, _: Pages, front: Arc<dyn Front>) -> SignIn {
        Box::pin(async move {
            // The other two come back from the browser by themselves.
            if !matches!(provider, ProviderId::ClaudeCode | ProviderId::GrokBot) {
                front.show(Prompt {
                    code: "ABCD-1234".into(),
                    page: "https://example.com/".into(),
                    prefilled: false,
                });
            }
            std::future::pending().await
        })
    }
    fn forget(&self, account: &AccountKey) -> bool {
        self.set_key(account, None)
    }
    fn browsers(self: Arc<Self>, account: AccountKey) -> Read<Option<Installed>> {
        let found = session(account.provider, self.site(&account)).map(|session| {
            let cookies = matches!(session, browser_sessions::Session::Cookies { .. });
            let firefox = cookies.then_some(Browser::Firefox);
            Installed {
                browsers: firefox
                    .into_iter()
                    .chain([Browser::Chrome, Browser::Edge])
                    .collect(),
                default: Some(Browser::Edge),
            }
        });
        Box::pin(async move { found })
    }
    /// Signed in in Edge and Firefox. Chrome keeps its cookies to itself.
    fn read_browser(self: Arc<Self>, account: AccountKey) -> Read<Outcome<Option<String>>> {
        let chosen = self
            .settings()
            .account(&account)
            .and_then(|saved| Browser::from_id(saved.browser.as_deref()?));
        Box::pin(async move {
            if !self.pause.is_zero() {
                tokio::time::sleep(self.pause).await;
            }
            match chosen.unwrap_or(Browser::Edge) {
                Browser::Chrome => Outcome::Closed(Browser::Chrome),
                browser => Outcome::Found(browser, Some("sample".into())),
            }
        })
    }
    fn storage(&self) -> Arc<dyn Storage> {
        self.storage.clone()
    }
    fn clock(&self) -> Arc<dyn Clock> {
        Arc::new(SystemClock)
    }
    fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch {
        Box::pin(async move {
            if !self.pause.is_zero() {
                tokio::time::sleep(self.pause).await;
            }
            let has_key = self.has_key(&account);
            let now = chrono::Utc::now();
            let mut usage = sample(account, has_key, self.began, now);
            demo_insight::check(&mut usage, now);
            usage
        })
    }
    fn reset_credits(self: Arc<Self>) -> BoxCredit {
        Box::pin(async move {
            let expires_at = self.began + TimeDelta::hours(20);
            CodexResetCreditsReading {
                summary: CodexResetCredits::Available {
                    count: 2,
                    next_expiry: Some(expires_at),
                },
                expiring: Some(vec![CodexResetCredit {
                    id: "sample".into(),
                    expires_at,
                }]),
            }
        })
    }
    /// One part of Codex is always down.
    fn service(self: Arc<Self>, feed: Feed) -> Read<Option<Vec<Component>>> {
        let down = matches!(feed, Feed::IncidentIo("status.openai.com")).then(|| {
            vec![Component::new("cli", "CLI", ServiceState::PartialOutage).with_group("Codex")]
        });
        Box::pin(async move { down })
    }
    fn status_page(self: Arc<Self>, source: Source) -> Read<Result<Vec<Service>, Failure>> {
        Box::pin(async move {
            if !self.pause.is_zero() {
                tokio::time::sleep(self.pause).await;
            }
            demo_insight::status(&source, chrono::Utc::now())
        })
    }
    fn ledger(self: Arc<Self>, provider: ProviderId) -> Read<Option<UsageLedger>> {
        Box::pin(async move { Some(ledger(provider, chrono::Utc::now())) })
    }
    fn prompt_cache(self: Arc<Self>, provider: ProviderId) -> Read<PromptCache> {
        let live = (provider == ProviderId::ClaudeCode).then(|| Session {
            name: None,
            lapse: Lapse {
                last_request: chrono::Utc::now() - TimeDelta::seconds(90),
                lifetime: HOUR,
            },
        });
        Box::pin(async move {
            PromptCache {
                live: live.into_iter().collect(),
                last_lapsed: None,
            }
        })
    }
    /// Made up, so nothing is asked of the network.
    fn latest_release(
        self: Arc<Self>,
        _: &'static str,
    ) -> Read<Result<Option<Release>, Unanswered>> {
        Box::pin(async { Ok(Some(updates::sample())) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_keeps_its_reset_time_until_it_resets() {
        let began: Instant = "2026-12-24T10:00:00Z".parse().unwrap();
        let resets = |minutes| {
            let codex = AccountKey::primary(ProviderId::Codex);
            let now = began + TimeDelta::minutes(minutes);
            sample(codex, true, began, now).windows[0]
                .resets_at
                .unwrap()
        };
        assert_eq!(resets(0), began + TimeDelta::minutes(95));
        assert_eq!(resets(94), resets(0));
        assert_eq!(resets(95), resets(0) + TimeDelta::hours(5));
        assert_eq!(resets(95 + 299), resets(95));
    }
}

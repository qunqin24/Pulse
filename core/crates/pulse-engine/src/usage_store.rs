//! The refresh loop's scheduling, cache reconciliation and route invalidation.
//! Mirrors the scheduling portion of Swift's `UsageStore`.
use crate::Instant;
use crate::adaptive_refresh::{self, Signals};
use crate::balance_ring::{BalanceBaselines, BalanceRing};
use crate::connection_diagnostic::ConnectionDiagnostic;
use crate::usage_cache::{UsageCache, recording_sole_route};
use crate::usage_store_pacing::{self, BatchResult, PASS_CEILING};
use chrono::TimeDelta;
use pulse_model::{
    AccountKey, Attempt, ProviderId, ProviderUsage, State, Unavailability, UsageRoute, UsageSource,
};
use pulse_platform::Clock;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Waker};

pub type BoxFetch = Pin<Box<dyn Future<Output = ProviderUsage> + Send>>;
pub type BoxCredit = Pin<Box<dyn Future<Output = CodexResetCreditsReading> + Send>>;

pub use pulse_providers::codex_account::{
    CodexResetCredit, CodexResetCredits, CodexResetCreditsReading,
};

pub trait UsageServices: Send + Sync {
    /// A reading has been taken over: as it is shown, and as it came back
    /// before the cache stood in for a failure.
    fn observe(&self, _reading: &ProviderUsage, _raw: &ProviderUsage) {}
    fn observe_reset_credits(
        &self,
        _credits: Option<&[CodexResetCredit]>,
        _account: &AccountKey,
        _at: Instant,
    ) {
    }
    fn forget_observations(&self, _account: &AccountKey) {}
    fn prepare_console(&self, _provider: ProviderId) {}
    fn clear_console_flag(&self, _provider: ProviderId) {}
    fn stored_key(&self, _provider: ProviderId) -> Option<String> {
        None
    }
    fn fetch(&self, account: AccountKey, key: Option<String>) -> BoxFetch;
    fn codex_reset_credits(&self) -> BoxCredit {
        Box::pin(async { CodexResetCreditsReading::default() })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Route {
    site: Option<String>,
    source: UsageSource,
    address: String,
}

#[derive(Clone)]
pub struct StoreSettings {
    enabled_ids: BTreeSet<String>,
    extras: Vec<AccountKey>,
    extensions: Vec<AccountKey>,
    pub is_panel_visible: bool,
    pub refresh_interval: Option<f64>,
    sources: BTreeMap<String, UsageSource>,
    sites: BTreeMap<String, String>,
    addresses: BTreeMap<String, String>,
    balance_bases: BTreeMap<String, pulse_providers::BalanceBasis>,
    balance_budgets: BTreeMap<String, f64>,
    low_balance_alerts: BTreeMap<String, f64>,
    card_parts: BTreeMap<String, BTreeSet<String>>,
    pub alerts_before_credit_expiry: bool,
    pinned_windows: BTreeMap<String, String>,
}

impl StoreSettings {
    pub fn new(enabled: Vec<AccountKey>) -> Self {
        let mut enabled_ids = BTreeSet::new();
        for account in &enabled {
            enabled_ids.insert(account.id());
        }
        Self {
            enabled_ids,
            extras: Vec::new(),
            extensions: Vec::new(),
            is_panel_visible: true,
            refresh_interval: None,
            sources: BTreeMap::new(),
            sites: BTreeMap::new(),
            addresses: BTreeMap::new(),
            balance_bases: BTreeMap::new(),
            balance_budgets: BTreeMap::new(),
            low_balance_alerts: BTreeMap::new(),
            card_parts: BTreeMap::new(),
            alerts_before_credit_expiry: false,
            pinned_windows: BTreeMap::new(),
        }
    }

    pub fn with_extra_account(mut self, account: AccountKey) -> Self {
        self.enabled_ids.insert(account.id());
        self.extras.push(account);
        self
    }

    /// An added account that is switched off, so that it can be switched on.
    pub fn with_idle_account(mut self, account: AccountKey) -> Self {
        self.extras.push(account);
        self
    }

    pub fn with_extensions(mut self, extensions: Vec<AccountKey>) -> Self {
        self.extensions = extensions;
        self
    }

    /// How one account is reached, for a store that is about to open. Changing
    /// these later goes through the store, which drops the old reading.
    pub fn with_route(
        mut self,
        account: &AccountKey,
        source: UsageSource,
        site: Option<&str>,
        address: Option<&str>,
    ) -> Self {
        let id = account.id();
        if source != UsageSource::Automatic {
            self.sources.insert(id.clone(), source);
        }
        if let Some(site) = site {
            self.sites.insert(id.clone(), site.to_owned());
        }
        if let Some(address) = address.map(str::trim).filter(|text| !text.is_empty()) {
            self.addresses.insert(id, address.to_owned());
        }
        self
    }

    /// What one account's money is measured against, for a store about to open.
    pub fn with_balance(
        mut self,
        account: &AccountKey,
        basis: pulse_providers::BalanceBasis,
        budget: Option<f64>,
    ) -> Self {
        self.balance_bases.insert(account.id(), basis);
        if let Some(budget) = budget {
            self.balance_budgets.insert(account.id(), budget);
        }
        self
    }

    pub fn with_panel_visible(mut self, visible: bool) -> Self {
        self.is_panel_visible = visible;
        self
    }

    fn all_accounts(&self) -> Vec<AccountKey> {
        let mut accounts: Vec<AccountKey> = ProviderId::ALL
            .iter()
            .copied()
            .filter(|provider| *provider != ProviderId::PulseExtension)
            .map(AccountKey::primary)
            .collect();
        accounts.extend(self.extras.iter().cloned());
        accounts.extend(self.extensions.iter().cloned());
        accounts
    }

    pub fn shown_accounts(&self) -> Vec<AccountKey> {
        self.all_accounts()
            .into_iter()
            .filter(|account| self.enabled_ids.contains(&account.id()))
            .collect()
    }

    pub fn needs_provider_selection(&self) -> bool {
        self.shown_accounts().is_empty()
    }

    pub fn is_enabled(&self, account: &AccountKey) -> bool {
        self.enabled_ids.contains(&account.id())
    }

    fn pulse_extension(&self, account: &AccountKey) -> bool {
        account.provider == ProviderId::PulseExtension
            && self.extensions.iter().any(|extension| extension == account)
    }

    fn source(&self, account: &AccountKey) -> UsageSource {
        self.sources
            .get(&account.id())
            .copied()
            .unwrap_or(UsageSource::Automatic)
    }

    fn site(&self, account: &AccountKey) -> Option<String> {
        if let Some(site) = self.sites.get(&account.id()) {
            return Some(site.clone());
        }
        match account.provider {
            ProviderId::Minimax | ProviderId::Qoder => Some("international".into()),
            ProviderId::StepFun => Some("china".into()),
            _ => None,
        }
    }

    fn server_address(&self, account: &AccountKey) -> String {
        self.addresses
            .get(&account.id())
            .map(|address| address.trim().to_owned())
            .unwrap_or_default()
    }

    fn balance_basis(&self, account: &AccountKey) -> pulse_providers::BalanceBasis {
        self.balance_bases
            .get(&account.id())
            .copied()
            .unwrap_or_default()
    }

    fn balance_budget(&self, account: &AccountKey) -> Option<f64> {
        self.balance_budgets.get(&account.id()).copied()
    }

    fn card_part_shown(&self, account: &AccountKey, part: &str) -> bool {
        self.card_parts
            .get(&account.id())
            .is_some_and(|parts| parts.contains(part))
    }

    fn reads_codex_reset_credits(&self) -> bool {
        let codex = AccountKey::primary(ProviderId::Codex);
        self.is_enabled(&codex)
            && (self.card_part_shown(&codex, "resetCredits") || self.alerts_before_credit_expiry)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyQuota {
    Confirmed,
    ConsoleReplaced,
}

#[derive(Clone)]
pub struct Timer {
    pub id: u64,
    pub deadline: Instant,
    pub wait: f64,
    valid: Arc<AtomicBool>,
}

impl Timer {
    pub fn is_valid(&self) -> bool {
        self.valid.load(Ordering::SeqCst)
    }
    pub fn time_interval(&self) -> f64 {
        0.0
    }
    pub fn is_repeating(&self) -> bool {
        false
    }
    pub fn fire_date(&self) -> Instant {
        self.deadline
    }
    fn invalidate(&self) {
        self.valid.store(false, Ordering::SeqCst);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageChange {
    Schedule,
    Selection,
    Accounts,
    All,
}

struct RunningFetch {
    account: AccountKey,
    future: BoxFetch,
    ready: Option<ProviderUsage>,
}

struct PassState {
    id: u64,
    single: Option<AccountKey>,
    primaries: Vec<RunningFetch>,
    primary_done: bool,
    extras: Vec<AccountKey>,
    next_extra: usize,
    current_extra: Option<RunningFetch>,
    extension_accounts: Vec<AccountKey>,
    extensions: Option<Vec<RunningFetch>>,
    wanted: HashSet<ProviderId>,
    previous_full: BTreeMap<String, ProviderUsage>,
    previous_single: Option<ProviderUsage>,
    results: Vec<BatchResult>,
    fetched_extras: Vec<(String, ProviderUsage, ProviderUsage)>,
    covering: Vec<AccountKey>,
}

struct CreditTask {
    ask: u64,
    future: BoxCredit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PassPoll {
    Pending,
    Progress,
    Done,
}

fn poll_future(future: &mut BoxFetch) -> Poll<ProviderUsage> {
    let mut context = Context::from_waker(Waker::noop());
    future.as_mut().poll(&mut context)
}

fn poll_credit(future: &mut BoxCredit) -> Poll<CodexResetCreditsReading> {
    let mut context = Context::from_waker(Waker::noop());
    future.as_mut().poll(&mut context)
}

pub fn spending_is_watched_locally(provider: ProviderId) -> bool {
    pulse_providers::registry::lookup(provider).is_none_or(|p| p.meta().watches_local_spending())
}

fn hand_written(provider: ProviderId) -> bool {
    use ProviderId::*;
    matches!(
        provider,
        ClaudeCode
            | Codex
            | Kiro
            | Antigravity
            | Cursor
            | OpenCodeGo
            | KimiCode
            | OllamaCloud
            | Zai
            | GlmCoding
            | Minimax
            | Copilot
            | Grok
            | GrokBot
            | Volcengine
            | CommandCode
            | DeepSeek
            | Devin
            | XiaomiMiMo
            | Sub2api
            | NewAPI
            | V2ex
            | Qoder
            | StepFun
            | PulseExtension
    )
}

fn keeps_own_credential(provider: ProviderId) -> bool {
    if hand_written(provider) {
        use ProviderId::*;
        return matches!(
            provider,
            OpenCodeGo
                | KimiCode
                | OllamaCloud
                | Zai
                | GlmCoding
                | Minimax
                | Copilot
                | Volcengine
                | CommandCode
                | DeepSeek
                | Devin
                | XiaomiMiMo
                | Sub2api
                | NewAPI
                | V2ex
                | Qoder
                | StepFun
        );
    }
    pulse_providers::registry::lookup(provider)
        .is_none_or(|p| !matches!(p.meta().credential, pulse_providers::Credential::LocalLogin))
}

fn billing_is_api(provider: ProviderId) -> bool {
    pulse_providers::registry::lookup(provider)
        .is_some_and(|p| matches!(p.meta().billing, pulse_providers::Billing::Api))
}

fn initial_state(account: &AccountKey) -> ProviderUsage {
    let provider = account.provider;
    if !account.is_primary() || !keeps_own_credential(provider) {
        return ProviderUsage::unavailable(account.clone(), Unavailability::Loading);
    }
    if provider == ProviderId::Copilot {
        return ProviderUsage::unavailable(account.clone(), Unavailability::NotSignedIn);
    }
    // Swift only consults profile.credential for profiled providers. Hand-written
    // services also have Rust metadata, but use different initial remedies.
    if hand_written(provider) {
        let reason = match provider {
            ProviderId::OllamaCloud
            | ProviderId::XiaomiMiMo
            | ProviderId::Qoder
            | ProviderId::StepFun => Unavailability::OllamaSessionMissing,
            _ => Unavailability::ApiKeyMissing,
        };
        return ProviderUsage::unavailable(account.clone(), reason);
    }
    if let Some(meta) = pulse_providers::registry::lookup(provider) {
        let meta = meta.meta();
        if matches!(
            meta.credential,
            pulse_providers::Credential::ApiKey { optional: true }
        ) || meta.asks_its_app
        {
            return ProviderUsage::unavailable(account.clone(), Unavailability::Loading);
        }
        if matches!(
            meta.credential,
            pulse_providers::Credential::SessionCookie { .. }
                | pulse_providers::Credential::BrowserStorage { .. }
        ) {
            return ProviderUsage::unavailable(account.clone(), Unavailability::SessionMissing);
        }
        return ProviderUsage::unavailable(account.clone(), Unavailability::ApiKeyMissing);
    }
    ProviderUsage::unavailable(account.clone(), Unavailability::ApiKeyMissing)
}

pub struct UsageStore {
    settings: StoreSettings,
    services: Arc<dyn UsageServices>,
    cache: UsageCache,
    clock: Arc<dyn Clock>,
    pub usage: BTreeMap<String, ProviderUsage>,
    pub diagnostics: BTreeMap<String, ConnectionDiagnostic>,
    is_refreshing: bool,
    refreshing_account: Option<AccountKey>,
    current_interval: f64,
    routes: BTreeMap<String, Route>,
    enabled: Vec<AccountKey>,
    login_revisions: BTreeMap<String, i64>,
    key_quotas: BTreeMap<String, KeyQuota>,
    api_keys: BTreeMap<String, String>,
    signals: Signals,
    asked_at: BTreeMap<String, Instant>,
    screens_asleep: bool,
    constrained: bool,
    last_agent_activity: Option<Instant>,
    queued: Vec<AccountKey>,
    queued_settings: BTreeMap<String, AccountKey>,
    queued_full_pass: bool,
    queued_timer: BTreeMap<String, AccountKey>,
    refresh_started_at: Option<Instant>,
    generation: u64,
    current_pass: u64,
    invalidated: BTreeSet<String>,
    last_look_refresh: Option<Instant>,
    pending_pass: Option<PassState>,
    pending_credits: Vec<CreditTask>,
    timer: Option<Timer>,
    next_timer_id: u64,
    codex_reset_credits: Option<CodexResetCredits>,
    codex_reset_credits_ask: u64,
    balances: BalanceBaselines,
}

impl UsageStore {
    pub fn new(
        settings: StoreSettings,
        services: Arc<dyn UsageServices>,
        cache: UsageCache,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let mut store = Self {
            balances: BalanceBaselines::with_storage(cache.storage()),
            routes: BTreeMap::new(),
            settings,
            services,
            cache,
            clock,
            usage: BTreeMap::new(),
            diagnostics: BTreeMap::new(),
            is_refreshing: false,
            refreshing_account: None,
            current_interval: adaptive_refresh::FLOOR,
            enabled: Vec::new(),
            login_revisions: BTreeMap::new(),
            key_quotas: BTreeMap::new(),
            api_keys: BTreeMap::new(),
            signals: Signals::default(),
            asked_at: BTreeMap::new(),
            screens_asleep: false,
            constrained: false,
            last_agent_activity: None,
            queued: Vec::new(),
            queued_settings: BTreeMap::new(),
            queued_full_pass: false,
            queued_timer: BTreeMap::new(),
            refresh_started_at: None,
            generation: 0,
            current_pass: 0,
            invalidated: BTreeSet::new(),
            last_look_refresh: None,
            pending_pass: None,
            pending_credits: Vec::new(),
            timer: None,
            next_timer_id: 1,
            codex_reset_credits: None,
            codex_reset_credits_ask: 0,
        };
        store.enabled = store.settings.shown_accounts();
        store.routes = store.compute_routes();
        for account in store.settings.all_accounts() {
            store.usage.insert(account.id(), initial_state(&account));
        }
        store
    }

    pub fn settings(&self) -> &StoreSettings {
        &self.settings
    }

    fn compute_routes(&self) -> BTreeMap<String, Route> {
        self.settings
            .all_accounts()
            .into_iter()
            .map(|account| {
                let route = Route {
                    site: self.settings.site(&account),
                    source: self.settings.source(&account),
                    address: self.settings.server_address(&account),
                };
                (account.id(), route)
            })
            .collect()
    }

    fn accepts(&self, account: &AccountKey) -> bool {
        self.enabled.contains(account)
            && self.settings.is_enabled(account)
            && !self.invalidated.contains(&account.id())
    }

    fn interval_for(&self, provider: ProviderId, now: Instant) -> f64 {
        self.settings.refresh_interval.unwrap_or_else(|| {
            adaptive_refresh::interval(&self.signals, spending_is_watched_locally(provider), now)
        })
    }

    pub fn current_interval(&self) -> f64 {
        self.current_interval
    }

    pub fn is_refreshing(&self) -> bool {
        self.is_refreshing
    }

    pub fn is_refreshing_account(&self, account: &AccountKey) -> bool {
        self.is_refreshing && self.refreshing_account.as_ref() == Some(account)
    }

    pub fn timer(&self) -> Option<Timer> {
        self.timer.clone()
    }

    pub fn codex_reset_credits(&self) -> Option<&CodexResetCredits> {
        self.codex_reset_credits.as_ref()
    }

    pub fn login_revision(&self, account: &AccountKey) -> i64 {
        self.login_revisions
            .get(&account.id())
            .copied()
            .unwrap_or(0)
    }

    pub fn usage(&self, account: &AccountKey) -> ProviderUsage {
        self.usage
            .get(&account.id())
            .cloned()
            .unwrap_or_else(|| ProviderUsage::unavailable(account.clone(), Unavailability::Loading))
    }

    pub fn diagnostic(&self, account: &AccountKey) -> Option<&ConnectionDiagnostic> {
        self.diagnostics.get(&account.id())
    }

    pub fn settings_mut(&mut self) -> &mut StoreSettings {
        &mut self.settings
    }

    pub fn set_panel_visible(&mut self, visible: bool) {
        if self.settings.is_panel_visible == visible {
            return;
        }
        self.settings.is_panel_visible = visible;
        self.settings_changed(UsageChange::Schedule);
    }

    pub fn set_refresh_interval(&mut self, interval: Option<f64>) {
        if self.settings.refresh_interval == interval {
            return;
        }
        self.settings.refresh_interval = interval;
        self.settings_changed(UsageChange::Schedule);
    }

    pub fn set_pinned_window(&mut self, account: &AccountKey, id: Option<&str>) {
        match id {
            Some(id) => {
                self.settings
                    .pinned_windows
                    .insert(account.id(), id.to_owned());
            }
            None => {
                self.settings.pinned_windows.remove(&account.id());
            }
        }
    }

    pub fn set_balance_basis(
        &mut self,
        basis: pulse_providers::BalanceBasis,
        account: &AccountKey,
    ) {
        let previous = self.settings.balance_basis(account);
        if previous == basis {
            return;
        }
        if basis == pulse_providers::BalanceBasis::default() {
            self.settings.balance_bases.remove(&account.id());
        } else {
            self.settings.balance_bases.insert(account.id(), basis);
        }
        self.settings_changed_accounts([account.clone()]);
    }

    pub fn set_balance_budget(&mut self, budget: Option<f64>, account: &AccountKey) {
        let previous = self.settings.balance_budget(account);
        if previous == budget {
            return;
        }
        match budget {
            Some(budget) => {
                self.settings.balance_budgets.insert(account.id(), budget);
            }
            None => {
                self.settings.balance_budgets.remove(&account.id());
            }
        }
        self.settings_changed_accounts([account.clone()]);
    }

    pub fn set_low_balance_alert(&mut self, amount: Option<f64>, account: &AccountKey) {
        let previous = self.settings.low_balance_alerts.get(&account.id()).copied();
        let next = amount.filter(|value| *value > 0.0);
        if previous == next {
            return;
        }
        match next {
            Some(amount) => {
                self.settings
                    .low_balance_alerts
                    .insert(account.id(), amount);
            }
            None => {
                self.settings.low_balance_alerts.remove(&account.id());
            }
        }
        self.settings_changed_accounts([account.clone()]);
    }

    pub fn set_source(&mut self, source: UsageSource, account: &AccountKey) {
        if self.settings.source(account) == source {
            return;
        }
        if source == UsageSource::Automatic {
            self.settings.sources.remove(&account.id());
        } else {
            self.settings.sources.insert(account.id(), source);
        }
        self.settings_changed_accounts([account.clone()]);
    }

    pub fn set_site(&mut self, site: &str, account: &AccountKey) {
        if self.settings.site(account).as_deref() == Some(site) {
            return;
        }
        self.settings.sites.insert(account.id(), site.to_owned());
        self.settings_changed_accounts([account.clone()]);
    }

    pub fn set_server_address(&mut self, address: &str, account: &AccountKey) {
        let trimmed = address.trim();
        let previous = self.settings.server_address(account);
        if previous == trimmed {
            return;
        }
        if trimmed.is_empty() {
            self.settings.addresses.remove(&account.id());
        } else {
            self.settings
                .addresses
                .insert(account.id(), trimmed.to_owned());
        }
        self.settings_changed_accounts([account.clone()]);
    }

    pub fn set_card_part(&mut self, account: &AccountKey, part: &str, shown: bool) {
        let parts = self.settings.card_parts.entry(account.id()).or_default();
        if shown {
            parts.insert(part.to_owned());
        } else {
            parts.remove(part);
        }
    }

    pub fn set_enabled(&mut self, enabled: bool, account: &AccountKey) {
        let changed = if enabled {
            self.settings.enabled_ids.insert(account.id())
        } else {
            self.settings.enabled_ids.remove(&account.id())
        };
        if changed {
            self.settings_changed(UsageChange::Selection);
        }
    }

    pub fn set_enabled_ids(&mut self, accounts: &[AccountKey]) {
        let next: BTreeSet<String> = accounts.iter().map(AccountKey::id).collect();
        if next == self.settings.enabled_ids {
            return;
        }
        self.settings.enabled_ids = next;
        self.settings_changed(UsageChange::Selection);
    }

    pub fn add_extra_account(&mut self, provider: ProviderId, slot: &str) -> AccountKey {
        let account = AccountKey {
            provider,
            slot: slot.into(),
        };
        self.settings.enabled_ids.insert(account.id());
        self.settings.extras.push(account.clone());
        self.settings_changed(UsageChange::Selection);
        account
    }

    /// Forgets an added account and everything held against it.
    pub fn remove_extra_account(&mut self, account: &AccountKey) {
        if account.is_primary() {
            return;
        }
        let id = account.id();
        let settings = &mut self.settings;
        settings.extras.retain(|extra| extra != account);
        settings.enabled_ids.remove(&id);
        settings.sources.remove(&id);
        settings.sites.remove(&id);
        settings.addresses.remove(&id);
        settings.balance_bases.remove(&id);
        settings.balance_budgets.remove(&id);
        settings.low_balance_alerts.remove(&id);
        settings.card_parts.remove(&id);
        settings.pinned_windows.remove(&id);
        self.settings_changed(UsageChange::Selection);
        self.forget_removed(account);
        self.balances.forget(account);
        self.routes.remove(&id);
        self.asked_at.remove(&id);
    }

    pub fn apply_extensions(&mut self, extensions: Vec<AccountKey>) {
        if extensions == self.settings.extensions {
            return;
        }
        let changed = extensions != self.settings.extensions;
        self.settings.extensions = extensions;
        if changed {
            self.settings_changed(UsageChange::Selection);
        }
    }

    /// None once nothing is watched. Read at the next scheduling, as on the Mac.
    pub fn note_agent_activity(&mut self, at: Option<Instant>) {
        self.last_agent_activity = at;
    }

    pub fn set_screens_asleep(&mut self, asleep: bool) {
        self.screens_asleep = asleep;
    }

    pub fn set_constrained(&mut self, constrained: bool) {
        self.constrained = constrained;
    }

    pub fn load_api_keys(&mut self, account: Option<&AccountKey>) {
        match account {
            Some(account) => self.reload_credential(account),
            None => {
                for provider in ProviderId::ALL {
                    if *provider != ProviderId::PulseExtension {
                        self.reload_credential(&AccountKey::primary(*provider));
                    }
                }
            }
        }
    }

    fn reload_credential(&mut self, account: &AccountKey) {
        if !account.is_primary() {
            return;
        }
        let provider = account.provider;
        let enabled = self.settings.is_enabled(account);
        if provider == ProviderId::OpenCodeGo || provider == ProviderId::DeepSeek {
            if enabled {
                self.services.prepare_console(provider);
            } else {
                self.services.clear_console_flag(provider);
            }
        }
        if !keeps_own_credential(provider) {
            return;
        }
        let key = if enabled {
            self.services.stored_key(provider)
        } else {
            None
        };
        match key {
            Some(key) => {
                self.api_keys.insert(provider.raw().to_owned(), key);
            }
            None => {
                self.api_keys.remove(provider.raw());
            }
        }
        if let Some(current) = self.usage.get(&account.id()) {
            if let State::Unavailable { reason } = current.state {
                if matches!(
                    reason,
                    Unavailability::Loading
                        | Unavailability::ApiKeyMissing
                        | Unavailability::OllamaSessionMissing
                        | Unavailability::SessionMissing
                        | Unavailability::LocalAppClosed
                        | Unavailability::ApiKeyRefused
                        | Unavailability::SignedOut
                        | Unavailability::NotSignedIn
                ) {
                    self.usage.insert(account.id(), initial_state(account));
                }
            }
        }
    }

    fn settings_changed_accounts(&mut self, accounts: impl IntoIterator<Item = AccountKey>) {
        let accounts: Vec<AccountKey> = accounts.into_iter().collect();
        self.settings_changed_with(UsageChange::Accounts, accounts);
    }

    pub fn settings_changed(&mut self, change: UsageChange) {
        self.settings_changed_with(change, Vec::new());
    }

    fn settings_changed_with(&mut self, change: UsageChange, edited: Vec<AccountKey>) {
        if self.settings.needs_provider_selection() {
            if change != UsageChange::Selection || self.enabled.is_empty() {
                return;
            }
            let old = self.enabled.clone();
            for account in &old {
                self.disown_requests(account);
            }
            self.enabled.clear();
            self.api_keys.clear();
            self.update_activity_monitor();
            self.schedule_next();
            return;
        }
        if change == UsageChange::Schedule {
            self.update_activity_monitor();
            self.schedule_next();
            return;
        }
        let shown = self.settings.shown_accounts();
        let added: Vec<AccountKey> = shown
            .iter()
            .filter(|account| !self.enabled.contains(account))
            .cloned()
            .collect();
        let removed: Vec<AccountKey> = self
            .enabled
            .iter()
            .filter(|account| !shown.contains(account))
            .cloned()
            .collect();
        for account in &removed {
            self.disown_requests(account);
        }
        self.enabled = shown.clone();
        let next_routes = self.compute_routes();
        let all_accounts = self.settings.all_accounts();
        let mut moved: Vec<AccountKey> = Vec::new();
        for (id, route) in &next_routes {
            if let Some(old) = self.routes.get(id) {
                if old != route {
                    if let Some(account) = all_accounts.iter().find(|account| account.id() == *id) {
                        self.invalidate_reading(account);
                        if !moved.contains(account) {
                            moved.push(account.clone());
                        }
                    }
                }
            }
        }
        self.routes = next_routes;
        if matches!(change, UsageChange::Selection | UsageChange::All) {
            self.update_activity_monitor();
        }
        if change != UsageChange::All {
            let mut targets: BTreeMap<String, AccountKey> = BTreeMap::new();
            for account in added.iter().chain(moved.iter()) {
                targets.insert(account.id(), account.clone());
            }
            if change == UsageChange::Accounts {
                for account in &edited {
                    targets.insert(account.id(), account.clone());
                }
            }
            let targets: Vec<AccountKey> = targets
                .into_values()
                .filter(|account| shown.contains(account))
                .collect();
            let mut affected: Vec<AccountKey> = Vec::new();
            for account in moved.iter().chain(added.iter()).chain(removed.iter()) {
                if !affected.contains(account) {
                    affected.push(account.clone());
                }
            }
            for account in &affected {
                self.reload_credential(account);
            }
            if targets.is_empty() {
                self.schedule_next();
            } else {
                self.refresh_full(false, Some(targets));
            }
            return;
        }
        self.load_api_keys(None);
        self.refresh_full(false, None);
    }

    fn update_activity_monitor(&mut self) {}

    fn disown_requests(&mut self, account: &AccountKey) {
        self.invalidated.insert(account.id());
        self.queued.retain(|queued| queued != account);
        self.queued_settings.remove(&account.id());
        if *account == AccountKey::primary(ProviderId::Codex) {
            self.codex_reset_credits_ask += 1;
            self.codex_reset_credits = None;
        }
    }

    fn forget_observations(&mut self, account: &AccountKey) {
        self.balances.forget(account);
        self.services.forget_observations(account);
    }

    fn invalidate_reading(&mut self, account: &AccountKey) {
        self.disown_requests(account);
        self.usage.insert(
            account.id(),
            ProviderUsage::unavailable(account.clone(), Unavailability::Loading),
        );
        self.diagnostics.remove(&account.id());
        self.key_quotas.remove(&account.id());
        self.forget_observations(account);
        let revision = self.login_revisions.entry(account.id()).or_insert(0);
        *revision += 1;
        self.cache.forget(account);
    }

    pub fn reset_reading(&mut self, account: &AccountKey) {
        self.invalidate_reading(account);
        self.refresh_account(account);
    }

    pub fn console_session_changed(&mut self, account: &AccountKey) {
        let source = self.settings.source(account);
        let keep = source == UsageSource::ApiKey
            || (source == UsageSource::Automatic && self.key_quotas.contains_key(&account.id()));
        if !keep {
            self.reset_reading(account);
            return;
        }
        self.disown_requests(account);
        let revision = self.login_revisions.entry(account.id()).or_insert(0);
        *revision += 1;
        self.key_quotas
            .insert(account.id(), KeyQuota::ConsoleReplaced);
        self.refresh_account(account);
    }

    pub fn forget_removed(&mut self, account: &AccountKey) {
        self.invalidate_reading(account);
        self.usage.remove(&account.id());
    }

    fn naming_held_back(&self, raw: ProviderUsage) -> ProviderUsage {
        raw
    }

    fn ringed(&mut self, raw: ProviderUsage) -> ProviderUsage {
        let account = raw.account.clone();
        let takes_ring = account.provider == ProviderId::PulseExtension
            || account.provider == ProviderId::XiaomiMiMo
            || billing_is_api(account.provider);
        if !takes_ring {
            return raw;
        }
        BalanceRing::applying(
            self.settings.balance_basis(&account),
            self.settings.balance_budget(&account),
            &raw,
            &mut self.balances,
            self.clock.now(),
        )
    }

    fn settle(&mut self, raw: ProviderUsage) -> (ProviderUsage, ProviderUsage) {
        let account = raw.account.clone();
        let provider = account.provider;
        if raw.state == State::Live
            && raw.reports_something()
            && (provider == ProviderId::DeepSeek || provider == ProviderId::OpenCodeGo)
        {
            if raw.origin == Some(UsageRoute::WebSession) {
                if self.key_quotas.remove(&account.id()) == Some(KeyQuota::ConsoleReplaced) {
                    self.forget_observations(&account);
                }
            } else {
                self.key_quotas
                    .entry(account.id())
                    .or_insert(KeyQuota::Confirmed);
            }
        }
        let answered = self.ringed(self.naming_held_back(raw));
        let fetched = self.cache.reconciled(answered.clone(), self.clock.now());
        (answered, fetched)
    }

    fn commit(&mut self, fetched: ProviderUsage, raw: ProviderUsage, id: &str) {
        let Some(account) = AccountKey::from_str(id).ok() else {
            return;
        };
        if !self.accepts(&account) {
            return;
        }
        let mut fetched = fetched;
        fetched.responses.clear();
        self.services.observe(&fetched, &raw);
        let previous = self.diagnostics.get(id).cloned();
        let diagnostic = ConnectionDiagnostic::new(
            &recording_sole_route(raw),
            &fetched,
            previous.as_ref(),
            self.clock.now(),
        );
        self.usage.insert(id.to_owned(), fetched);
        self.diagnostics.insert(id.to_owned(), diagnostic);
    }

    fn fetch_key(&self, account: &AccountKey, live_key: bool) -> Option<String> {
        if !account.is_primary() {
            return None;
        }
        let provider = account.provider;
        if live_key {
            if keeps_own_credential(provider) {
                self.api_keys
                    .get(provider.raw())
                    .cloned()
                    .or_else(|| self.services.stored_key(provider))
            } else {
                None
            }
        } else {
            self.api_keys.get(provider.raw()).cloned()
        }
    }

    fn fetch_running(&self, account: &AccountKey, live_key: bool) -> RunningFetch {
        let key = self.fetch_key(account, live_key);
        RunningFetch {
            account: account.clone(),
            future: self.services.fetch(account.clone(), key),
            ready: None,
        }
    }

    pub fn refresh(&mut self, due_only: bool) {
        self.refresh_full(due_only, None);
    }

    fn refresh_full(&mut self, due_only: bool, targets: Option<Vec<AccountKey>>) {
        if self.settings.needs_provider_selection() {
            return;
        }
        let now = self.clock.now();
        if self.is_refreshing
            && self
                .refresh_started_at
                .is_some_and(|started| (now - started).as_seconds_f64() > PASS_CEILING)
        {
            self.is_refreshing = false;
            self.generation += 1;
            self.pending_pass = None;
        }
        if self.is_refreshing {
            if let Some(targets) = targets {
                for account in targets {
                    self.queued_settings.insert(account.id(), account);
                }
            } else if due_only {
                self.queued_timer = self
                    .enabled
                    .iter()
                    .map(|account| (account.id(), account.clone()))
                    .collect();
            } else {
                self.queued_full_pass = true;
            }
            return;
        }
        self.is_refreshing = true;
        self.refresh_started_at = Some(now);
        self.refreshing_account = None;
        self.generation += 1;
        self.current_pass = self.generation;
        self.invalidated.clear();
        let pass_id = self.current_pass;
        let previous_full = self.usage.clone();
        let target_ids: Option<BTreeSet<String>> = targets
            .as_ref()
            .map(|targets| targets.iter().map(AccountKey::id).collect());
        let accounts: Vec<AccountKey> = self
            .settings
            .shown_accounts()
            .into_iter()
            .filter(|account| {
                target_ids
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&account.id()))
            })
            .collect();
        let wanted = usage_store_pacing::providers_to_ask(
            &accounts,
            due_only,
            &self.asked_at,
            |provider| self.interval_for(provider, now),
            now,
        );
        for provider in &wanted {
            self.asked_at
                .insert(AccountKey::primary(*provider).id(), now);
        }
        let asked_primaries: Vec<AccountKey> = accounts
            .iter()
            .filter(|account| account.is_primary() && wanted.contains(&account.provider))
            .cloned()
            .collect();
        let extras: Vec<AccountKey> = accounts
            .iter()
            .filter(|account| {
                !account.is_primary() && account.provider != ProviderId::PulseExtension
            })
            .cloned()
            .collect();
        let extension_accounts: Vec<AccountKey> = accounts
            .iter()
            .filter(|account| self.settings.pulse_extension(account))
            .cloned()
            .collect();
        let primaries = asked_primaries
            .into_iter()
            .map(|account| self.fetch_running(&account, false))
            .collect();
        self.pending_pass = Some(PassState {
            id: pass_id,
            single: None,
            primaries,
            primary_done: false,
            extras,
            next_extra: 0,
            current_extra: None,
            extension_accounts,
            extensions: None,
            wanted,
            previous_full,
            previous_single: None,
            results: Vec::new(),
            fetched_extras: Vec::new(),
            covering: accounts,
        });
    }

    pub fn refresh_account(&mut self, account: &AccountKey) {
        if self.settings.needs_provider_selection() || !self.settings.is_enabled(account) {
            return;
        }
        let now = self.clock.now();
        if self.is_refreshing
            && self
                .refresh_started_at
                .is_some_and(|started| (now - started).as_seconds_f64() > PASS_CEILING)
        {
            self.is_refreshing = false;
            self.pending_pass = None;
        }
        if self.is_refreshing {
            if !self.queued.contains(account) {
                self.queued.push(account.clone());
            }
            return;
        }
        self.is_refreshing = true;
        self.refresh_started_at = Some(now);
        self.refreshing_account = Some(account.clone());
        if account.is_primary() {
            self.asked_at.insert(account.id(), now);
        }
        self.generation += 1;
        self.current_pass = self.generation;
        self.invalidated.clear();
        let pass_id = self.current_pass;
        let previous_single = self.usage.get(&account.id()).cloned();
        let running = self.fetch_running(account, true);
        self.pending_pass = Some(PassState {
            id: pass_id,
            single: Some(account.clone()),
            primaries: vec![running],
            primary_done: false,
            extras: Vec::new(),
            next_extra: 0,
            current_extra: None,
            extension_accounts: Vec::new(),
            extensions: None,
            wanted: HashSet::from([account.provider]),
            previous_full: BTreeMap::new(),
            previous_single,
            results: Vec::new(),
            fetched_extras: Vec::new(),
            covering: vec![account.clone()],
        });
    }

    fn collect_primaries(&mut self, pass: &mut PassState) -> bool {
        let mut all_ready = true;
        for running in &mut pass.primaries {
            if running.ready.is_none() {
                match poll_future(&mut running.future) {
                    Poll::Ready(ready) => running.ready = Some(ready),
                    Poll::Pending => all_ready = false,
                }
            }
        }
        all_ready
    }

    fn start_next_extra(&mut self, pass: &mut PassState) -> bool {
        while pass.next_extra < pass.extras.len() {
            let Some(account) = pass.extras.get(pass.next_extra).cloned() else {
                break;
            };
            pass.next_extra += 1;
            if !self.accepts(&account) {
                continue;
            }
            pass.current_extra = Some(self.fetch_running(&account, false));
            return true;
        }
        false
    }

    fn start_extensions(&mut self, pass: &mut PassState) {
        if pass.extensions.is_some() {
            return;
        }
        let mut running = Vec::new();
        for account in &pass.extension_accounts {
            if self.accepts(account) {
                running.push(self.fetch_running(account, false));
            }
        }
        pass.extensions = Some(running);
    }

    fn finish_full(&mut self, mut pass: PassState) {
        pass.results
            .retain(|result| self.accepts(&AccountKey::primary(result.provider)));
        for (id, fetched, raw) in pass.fetched_extras {
            self.commit(fetched, raw, &id);
        }
        for result in &pass.results {
            let id = AccountKey::primary(result.provider).id();
            self.commit(result.fetched.clone(), result.raw.clone(), &id);
        }
        self.is_refreshing = false;
        self.refresh_started_at = None;
        self.refreshing_account = None;
        if usage_store_pacing::did_anything_move(&pass.results, &pass.previous_full) {
            self.signals.last_change = Some(self.clock.now());
        }
        if pass.wanted.contains(&ProviderId::Codex)
            && self.accepts(&AccountKey::primary(ProviderId::Codex))
        {
            self.refresh_codex_reset_credits();
        }
        self.schedule_next();
        self.run_queued(&pass.covering);
    }

    fn poll_full(&mut self, pass: &mut PassState) -> PassPoll {
        if !pass.primary_done {
            if !self.collect_primaries(pass) {
                return PassPoll::Pending;
            }
            let mut ready: Vec<(AccountKey, ProviderUsage)> = Vec::new();
            for running in &mut pass.primaries {
                let Some(raw) = running.ready.take() else {
                    return PassPoll::Pending;
                };
                ready.push((running.account.clone(), raw));
            }
            for (account, raw) in ready {
                if !self.accepts(&account) {
                    continue;
                }
                let (answered, fetched) = self.settle(raw);
                pass.results.push(BatchResult {
                    provider: account.provider,
                    raw: answered,
                    fetched,
                });
            }
            pass.primary_done = true;
            if self.start_next_extra(pass) {
                return PassPoll::Progress;
            }
            self.start_extensions(pass);
            return PassPoll::Progress;
        }
        if let Some(running) = &mut pass.current_extra {
            if running.ready.is_none() {
                match poll_future(&mut running.future) {
                    Poll::Ready(ready) => running.ready = Some(ready),
                    Poll::Pending => return PassPoll::Pending,
                }
            }
            let Some(running) = pass.current_extra.take() else {
                return PassPoll::Pending;
            };
            let Some(raw) = running.ready else {
                return PassPoll::Pending;
            };
            let account = running.account;
            if self.accepts(&account) {
                let (answered, fetched) = self.settle(raw);
                pass.fetched_extras.push((account.id(), fetched, answered));
            }
            if self.start_next_extra(pass) {
                return PassPoll::Progress;
            }
            self.start_extensions(pass);
            return PassPoll::Progress;
        }
        if pass.extensions.is_none() {
            self.start_extensions(pass);
            return PassPoll::Progress;
        }
        if let Some(extensions) = &mut pass.extensions {
            let mut all_ready = true;
            for running in extensions.iter_mut() {
                if running.ready.is_none() {
                    match poll_future(&mut running.future) {
                        Poll::Ready(ready) => running.ready = Some(ready),
                        Poll::Pending => all_ready = false,
                    }
                }
            }
            if !all_ready {
                return PassPoll::Pending;
            }
            let mut ready = Vec::new();
            for running in extensions.iter_mut() {
                let Some(raw) = running.ready.take() else {
                    return PassPoll::Pending;
                };
                ready.push((running.account.clone(), raw));
            }
            for (account, raw) in ready {
                if !self.accepts(&account) {
                    continue;
                }
                let (answered, fetched) = self.settle(raw);
                pass.fetched_extras.push((account.id(), fetched, answered));
            }
            let pass_id = pass.id;
            if pass_id == self.current_pass {
                let state = std::mem::replace(
                    pass,
                    PassState {
                        id: pass_id,
                        single: None,
                        primaries: Vec::new(),
                        primary_done: true,
                        extras: Vec::new(),
                        next_extra: 0,
                        current_extra: None,
                        extension_accounts: Vec::new(),
                        extensions: Some(Vec::new()),
                        wanted: HashSet::new(),
                        previous_full: BTreeMap::new(),
                        previous_single: None,
                        results: Vec::new(),
                        fetched_extras: Vec::new(),
                        covering: Vec::new(),
                    },
                );
                self.finish_full(state);
            }
            return PassPoll::Done;
        }
        PassPoll::Pending
    }

    fn poll_pass(&mut self) -> PassPoll {
        let Some(mut pass) = self.pending_pass.take() else {
            return PassPoll::Pending;
        };
        if let Some(account) = pass.single.clone() {
            let ready = {
                let Some(running) = pass.primaries.first_mut() else {
                    return PassPoll::Done;
                };
                if running.ready.is_none() {
                    match poll_future(&mut running.future) {
                        Poll::Ready(raw) => running.ready = Some(raw),
                        Poll::Pending => {
                            self.pending_pass = Some(pass);
                            return PassPoll::Pending;
                        }
                    }
                }
                running.ready.take()
            };
            let Some(raw) = ready else {
                self.pending_pass = Some(pass);
                return PassPoll::Pending;
            };
            if pass.id != self.current_pass {
                return PassPoll::Done;
            }
            if self.accepts(&account) {
                let (answered, fetched) = self.settle(raw);
                if pass.id == self.current_pass && self.accepts(&account) {
                    self.commit(fetched.clone(), answered, &account.id());
                    let previous_windows = pass
                        .previous_single
                        .as_ref()
                        .map(|previous| previous.windows.clone());
                    if previous_windows.as_deref() != Some(fetched.windows.as_slice()) {
                        self.signals.last_change = Some(self.clock.now());
                    }
                }
            }
            self.is_refreshing = false;
            self.refresh_started_at = None;
            self.refreshing_account = None;
            if account == AccountKey::primary(ProviderId::Codex) && self.accepts(&account) {
                self.refresh_codex_reset_credits();
            }
            self.schedule_next();
            self.run_queued(&[account]);
            return PassPoll::Done;
        }
        match self.poll_full(&mut pass) {
            PassPoll::Pending => {
                self.pending_pass = Some(pass);
                PassPoll::Pending
            }
            PassPoll::Progress => {
                self.pending_pass = Some(pass);
                PassPoll::Progress
            }
            PassPoll::Done => PassPoll::Done,
        }
    }

    pub fn drive(&mut self) {
        loop {
            let mut progress = false;
            if self.pending_pass.is_some() {
                match self.poll_pass() {
                    PassPoll::Pending => {}
                    PassPoll::Progress | PassPoll::Done => progress = true,
                }
            }
            let tasks = std::mem::take(&mut self.pending_credits);
            let mut remaining = Vec::new();
            for mut task in tasks {
                match poll_credit(&mut task.future) {
                    Poll::Ready(reading) => {
                        progress = true;
                        self.finish_credit(task.ask, reading);
                    }
                    Poll::Pending => remaining.push(task),
                }
            }
            self.pending_credits = remaining;
            if !progress {
                break;
            }
        }
    }

    fn finish_credit(&mut self, ask: u64, reading: CodexResetCreditsReading) {
        if ask != self.codex_reset_credits_ask || !self.settings.reads_codex_reset_credits() {
            return;
        }
        let codex = AccountKey::primary(ProviderId::Codex);
        if self.settings.card_part_shown(&codex, "resetCredits") {
            self.codex_reset_credits = Some(reading.summary);
        }
        if self.settings.alerts_before_credit_expiry {
            self.services.observe_reset_credits(
                reading.expiring.as_deref(),
                &codex,
                self.clock.now(),
            );
        }
    }

    pub fn refresh_codex_reset_credits(&mut self) {
        self.codex_reset_credits_ask += 1;
        let ask = self.codex_reset_credits_ask;
        let codex = AccountKey::primary(ProviderId::Codex);
        let shows = self.settings.card_part_shown(&codex, "resetCredits");
        if !shows || !self.settings.is_enabled(&codex) {
            self.codex_reset_credits = None;
        }
        if !self.settings.reads_codex_reset_credits() {
            return;
        }
        let future = self.services.codex_reset_credits();
        self.pending_credits.push(CreditTask { ask, future });
    }

    fn run_queued(&mut self, covering: &[AccountKey]) {
        if self.queued_full_pass {
            self.queued_full_pass = false;
            self.queued_timer.clear();
            self.queued.clear();
            self.queued_settings.clear();
            self.refresh_full(false, None);
            return;
        }
        if !self.queued_timer.is_empty() {
            for account in covering.iter().filter(|account| !account.is_primary()) {
                self.queued_timer.remove(&account.id());
            }
        }
        while !self.queued.is_empty() {
            let account = self.queued.remove(0);
            if !self.settings.is_enabled(&account) {
                continue;
            }
            self.queued_settings.remove(&account.id());
            self.refresh_account(&account);
            return;
        }
        let edited: Vec<AccountKey> = self
            .queued_settings
            .values()
            .filter(|account| self.enabled.contains(account))
            .cloned()
            .collect();
        self.queued_settings.clear();
        if !edited.is_empty() {
            self.refresh_full(false, Some(edited));
            return;
        }
        if !self.queued_timer.is_empty() {
            let remaining: Vec<AccountKey> = self
                .queued_timer
                .values()
                .filter(|account| self.enabled.contains(account))
                .cloned()
                .collect();
            self.queued_timer.clear();
            if !remaining.is_empty() {
                self.refresh_full(true, Some(remaining));
            }
        }
    }

    fn invalidate_timer(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
    }

    pub fn stop(&mut self) {
        self.invalidate_timer();
    }

    fn schedule_next(&mut self) {
        self.invalidate_timer();
        if self.settings.needs_provider_selection() {
            return;
        }
        self.signals.is_panel_visible = self.settings.is_panel_visible;
        self.signals.is_constrained = self.screens_asleep || self.constrained;
        self.signals.last_agent_activity = self.last_agent_activity;
        let now = self.clock.now();
        let waits: Vec<f64> = self
            .settings
            .shown_accounts()
            .into_iter()
            .filter(|account| account.is_primary())
            .map(|account| {
                let due = self.interval_for(account.provider, now);
                match self.asked_at.get(&account.id()) {
                    None => 0.0,
                    Some(asked) => (due - (now - *asked).as_seconds_f64()).max(0.0),
                }
            })
            .collect();
        let adaptive = adaptive_refresh::interval(&self.signals, true, now);
        let wait = usage_store_pacing::timer_wait(&waits, self.settings.refresh_interval, adaptive);
        self.current_interval = self.settings.refresh_interval.unwrap_or(adaptive);
        let id = self.next_timer_id;
        self.next_timer_id = self.next_timer_id.saturating_add(1);
        let timer = Timer {
            id,
            deadline: now + TimeDelta::milliseconds((wait * 1000.0).round() as i64),
            wait,
            valid: Arc::new(AtomicBool::new(true)),
        };
        self.timer = Some(timer);
    }

    fn is_overdue(&self) -> bool {
        let Some(newest) = self
            .usage
            .values()
            .filter_map(|usage| usage.observed_at)
            .max()
        else {
            return false;
        };
        (self.clock.now() - newest).as_seconds_f64() > self.current_interval * 2.0 + 60.0
    }

    pub fn note_looked(&mut self) {
        let now = self.clock.now();
        self.signals.last_looked = Some(now);
        let asked = self
            .last_look_refresh
            .is_some_and(|at| (now - at).as_seconds_f64() < 30.0);
        if !asked && (self.current_interval > adaptive_refresh::FLOOR || self.is_overdue()) {
            self.last_look_refresh = Some(now);
            self.refresh_full(false, None);
        } else {
            self.schedule_next();
        }
    }

    pub fn tick(&mut self) -> bool {
        let now = self.clock.now();
        let due = self
            .timer
            .as_ref()
            .is_some_and(|timer| timer.is_valid() && now >= timer.deadline);
        if !due {
            return false;
        }
        self.invalidate_timer();
        self.refresh_full(true, None);
        true
    }

    /// Fires the one-shot timer immediately, as a run loop would.
    pub fn fire_timer(&mut self) -> bool {
        let valid = self.timer.as_ref().is_some_and(Timer::is_valid);
        if !valid {
            return false;
        }
        self.invalidate_timer();
        self.refresh_full(true, None);
        true
    }
}

// Re-export useful marker for callers writing diagnostics.
pub fn attempt(route: UsageRoute, state: State) -> Attempt {
    Attempt {
        route,
        state,
        discarded_for_account_mismatch: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Instant;
    use pulse_model::{CreditAmount, Kind, UsageWindow};
    use pulse_platform::Storage;
    use pulse_platform::replay::{FixedClock, MemoryStorage};
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;

    const NOW_SECONDS: i64 = 1_800_000_000;

    fn base_now() -> Instant {
        Instant::from_timestamp(NOW_SECONDS, 0).unwrap_or(Instant::UNIX_EPOCH)
    }

    fn new_clock() -> Arc<FixedClock> {
        Arc::new(FixedClock::frozen(base_now()))
    }

    fn advance(clock: &FixedClock, seconds: i64) {
        let _ = clock.advance(TimeDelta::seconds(seconds));
    }

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn account_ids(accounts: &[AccountKey]) -> Vec<String> {
        accounts.iter().map(AccountKey::id).collect()
    }

    fn account_id_set(accounts: &HashSet<AccountKey>) -> HashSet<String> {
        accounts.iter().map(AccountKey::id).collect()
    }

    fn kiro() -> AccountKey {
        AccountKey::primary(ProviderId::Kiro)
    }
    fn cursor() -> AccountKey {
        AccountKey::primary(ProviderId::Cursor)
    }
    fn antigravity() -> AccountKey {
        AccountKey::primary(ProviderId::Antigravity)
    }
    fn extra(provider: ProviderId, slot: &str) -> AccountKey {
        AccountKey {
            provider,
            slot: slot.into(),
        }
    }

    fn live_reading(account: AccountKey, used: f64) -> ProviderUsage {
        let mut usage = ProviderUsage::new(account, State::Live, Some(base_now()));
        usage.windows = vec![UsageWindow::new(
            "five-hour",
            Kind::FiveHour,
            used,
            18_000,
            None,
        )];
        usage
    }

    fn balance_reading(account: AccountKey, amount: f64) -> ProviderUsage {
        let mut usage = ProviderUsage::new(account, State::Live, Some(base_now()));
        usage.credit_remaining = Some(CreditAmount {
            amount,
            currency: "USD".into(),
        });
        usage.has_balance = true;
        usage
    }

    type Answer = Arc<dyn Fn(AccountKey, usize) -> BoxFetch + Send + Sync>;
    type CreditAnswer = Arc<dyn Fn(usize) -> BoxCredit + Send + Sync>;

    #[derive(Default)]
    struct Asks {
        log: Mutex<Vec<AccountKey>>,
    }

    impl Asks {
        fn record(&self, account: &AccountKey) -> usize {
            let mut log = lock(&self.log);
            log.push(account.clone());
            log.iter().filter(|entry| *entry == account).count()
        }
        fn all(&self) -> Vec<AccountKey> {
            lock(&self.log).clone()
        }
        fn count(&self, account: &AccountKey) -> usize {
            lock(&self.log)
                .iter()
                .filter(|entry| *entry == account)
                .count()
        }
        fn accounts(&self) -> HashSet<AccountKey> {
            lock(&self.log).iter().cloned().collect()
        }
    }

    struct Gate(AtomicBool);

    impl Gate {
        fn new() -> Arc<Self> {
            Arc::new(Self(AtomicBool::new(false)))
        }
        fn open(&self) {
            self.0.store(true, Ordering::SeqCst);
        }
        fn is_open(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }
    }

    struct GateFuture(Arc<Gate>);

    impl Future for GateFuture {
        type Output = ();
        fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
            if self.0.is_open() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        }
    }

    fn gated_reading(gate: Arc<Gate>, reading: ProviderUsage) -> BoxFetch {
        Box::pin(async move {
            GateFuture(gate).await;
            reading
        })
    }

    fn ready_reading(reading: ProviderUsage) -> BoxFetch {
        Box::pin(async move { reading })
    }

    struct FakeServices {
        asks: Asks,
        loaded_keys: Mutex<Vec<ProviderId>>,
        warmed: Mutex<Vec<ProviderId>>,
        cleared: Mutex<Vec<ProviderId>>,
        answer: Answer,
        credits_started: AtomicUsize,
        credits_observed: AtomicUsize,
        forgotten: Mutex<Vec<AccountKey>>,
        credit_answer: Mutex<CreditAnswer>,
    }

    impl FakeServices {
        fn new(answer: Answer) -> Arc<Self> {
            let default_credit: CreditAnswer =
                Arc::new(|_| Box::pin(async { CodexResetCreditsReading::default() }));
            Arc::new(Self {
                asks: Asks::default(),
                loaded_keys: Mutex::new(Vec::new()),
                warmed: Mutex::new(Vec::new()),
                cleared: Mutex::new(Vec::new()),
                answer,
                credits_started: AtomicUsize::new(0),
                credits_observed: AtomicUsize::new(0),
                forgotten: Mutex::new(Vec::new()),
                credit_answer: Mutex::new(default_credit),
            })
        }

        fn immediate_used(used: f64) -> Arc<Self> {
            Self::new(Arc::new(move |account, _| {
                ready_reading(live_reading(account, used))
            }))
        }

        fn set_credit_answer(&self, answer: CreditAnswer) {
            *lock(&self.credit_answer) = answer;
        }

        fn loaded(&self) -> Vec<ProviderId> {
            lock(&self.loaded_keys).clone()
        }
        fn warmed_providers(&self) -> Vec<ProviderId> {
            lock(&self.warmed).clone()
        }
        fn cleared_providers(&self) -> Vec<ProviderId> {
            lock(&self.cleared).clone()
        }
        fn credit_calls(&self) -> usize {
            self.credits_started.load(Ordering::SeqCst)
        }
    }

    impl UsageServices for FakeServices {
        fn forget_observations(&self, account: &AccountKey) {
            lock(&self.forgotten).push(account.clone());
        }
        fn observe_reset_credits(
            &self,
            _: Option<&[CodexResetCredit]>,
            account: &AccountKey,
            _: Instant,
        ) {
            assert_eq!(account.provider, ProviderId::Codex);
            self.credits_observed.fetch_add(1, Ordering::SeqCst);
        }
        fn prepare_console(&self, provider: ProviderId) {
            lock(&self.warmed).push(provider);
        }
        fn clear_console_flag(&self, provider: ProviderId) {
            lock(&self.cleared).push(provider);
        }
        fn stored_key(&self, provider: ProviderId) -> Option<String> {
            lock(&self.loaded_keys).push(provider);
            None
        }
        fn fetch(&self, account: AccountKey, _key: Option<String>) -> BoxFetch {
            let count = self.asks.record(&account);
            (self.answer)(account, count)
        }
        fn codex_reset_credits(&self) -> BoxCredit {
            let number = self.credits_started.fetch_add(1, Ordering::SeqCst) + 1;
            let answer = {
                let guard = lock(&self.credit_answer);
                Arc::clone(&guard)
            };
            answer(number)
        }
    }

    fn make_store(
        settings: StoreSettings,
        services: Arc<FakeServices>,
        clock: Arc<FixedClock>,
    ) -> (UsageStore, Arc<MemoryStorage>) {
        let storage = Arc::new(MemoryStorage::default());
        let cache = UsageCache::new(Arc::clone(&storage) as Arc<dyn Storage>);
        let store = UsageStore::new(
            settings,
            services,
            cache,
            Arc::clone(&clock) as Arc<dyn Clock>,
        );
        (store, storage)
    }

    fn make_kc_store(
        services: Arc<FakeServices>,
        clock: Arc<FixedClock>,
    ) -> (UsageStore, Arc<MemoryStorage>) {
        make_store(StoreSettings::new(vec![kiro(), cursor()]), services, clock)
    }

    fn tick_after(store: &mut UsageStore, clock: &FixedClock, seconds: i64) -> bool {
        advance(clock, seconds);
        store.tick()
    }

    // UsageStoreSchedulingTests.disabledProvidersAreNotFetched
    #[test]
    fn disabled_providers_are_not_fetched() {
        let services = FakeServices::immediate_used(0.2);
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), clock);
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        assert_eq!(
            account_id_set(&services.asks.accounts()),
            HashSet::from(["kiro".to_string(), "cursor".to_string()])
        );
        let diagnostics: HashSet<String> = store.diagnostics.keys().cloned().collect();
        assert_eq!(diagnostics, HashSet::from([kiro().id(), cursor().id()]));
        assert!(!store.diagnostics.contains_key(&antigravity().id()));
        assert_eq!(
            store.usage(&antigravity()).state,
            State::Unavailable {
                reason: Unavailability::Loading
            }
        );
        assert_eq!(store.usage(&kiro()).state, State::Live);
        store.stop();
    }

    // UsageStoreSchedulingTests.disabledAccountIsNotFetchedOnItsOwn
    #[test]
    fn disabled_account_is_not_fetched_on_its_own() {
        let services = FakeServices::immediate_used(0.2);
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), clock);
        store.refresh_account(&antigravity());
        assert!(!store.is_refreshing());
        store.drive();
        assert!(services.asks.all().is_empty());
        assert!(store.diagnostics.is_empty());
        store.stop();
    }

    // UsageStoreSchedulingTests.singleRefreshIsNotAPass
    #[test]
    fn single_refresh_is_not_a_pass() {
        let services = FakeServices::immediate_used(0.2);
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), clock);
        store.refresh_account(&kiro());
        assert!(store.is_refreshing_account(&kiro()));
        assert!(!store.is_refreshing_account(&cursor()));
        store.drive();
        assert_eq!(account_ids(&services.asks.all()), vec!["kiro".to_string()]);
        let diagnostics: HashSet<String> = store.diagnostics.keys().cloned().collect();
        assert_eq!(diagnostics, HashSet::from([kiro().id()]));
        assert_eq!(
            store.usage(&cursor()).state,
            State::Unavailable {
                reason: Unavailability::Loading
            }
        );
        store.stop();
    }

    // UsageStoreSchedulingTests.addedAccountsFollowThePrimaries
    #[test]
    fn added_accounts_follow_the_primaries() {
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let extra_account = extra(ProviderId::ClaudeCode, "second");
        let extra_for_answer = extra_account.clone();
        let services = FakeServices::new(Arc::new(move |account, _| {
            let reading = live_reading(account.clone(), 0.3);
            if account.is_primary() {
                gated_reading(Arc::clone(&gate_for_answer), reading)
            } else {
                let _ = &extra_for_answer;
                ready_reading(reading)
            }
        }));
        let clock = new_clock();
        let settings =
            StoreSettings::new(vec![kiro(), cursor()]).with_extra_account(extra_account.clone());
        let (mut store, _) = make_store(settings, Arc::clone(&services), clock);
        store.refresh(false);
        store.drive();
        assert_eq!(
            account_id_set(&services.asks.accounts()),
            HashSet::from(["kiro".to_string(), "cursor".to_string()])
        );
        assert!(!services.asks.accounts().contains(&extra_account));
        gate.open();
        store.drive();
        assert!(services.asks.accounts().contains(&extra_account));
        assert!(!store.is_refreshing());
        assert_eq!(store.usage(&extra_account).state, State::Live);
        store.stop();
    }

    #[test]
    fn an_idle_account_can_be_switched_on_and_a_removed_one_leaves_nothing() {
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let gateway = extra(ProviderId::Sub2api, "second");
        let services = FakeServices::new(Arc::new(move |account, count| {
            let mut reading = live_reading(account.clone(), 0.3);
            if account.is_primary() {
                return ready_reading(reading);
            }
            reading.windows.clear();
            reading.has_balance = true;
            reading.credit_remaining = Some(pulse_model::CreditAmount {
                amount: 40.,
                currency: "USD".into(),
            });
            if count == 1 {
                ready_reading(reading)
            } else {
                gated_reading(Arc::clone(&gate_for_answer), reading)
            }
        }));
        let settings = StoreSettings::new(vec![kiro()])
            .with_idle_account(gateway.clone())
            .with_route(
                &gateway,
                UsageSource::ApiKey,
                None,
                Some("https://example.com"),
            );
        let (mut store, storage) = make_store(settings, Arc::clone(&services), new_clock());
        store.refresh(false);
        store.drive();
        assert!(!services.asks.accounts().contains(&gateway));

        store.set_enabled(true, &gateway);
        store.drive();
        assert_eq!(store.usage(&gateway).state, State::Live);
        let written = |storage: &MemoryStorage| {
            ["last-readings.json", "balance-baseline.json"].map(|name| {
                storage
                    .load(name)
                    .is_some_and(|bytes| String::from_utf8_lossy(&bytes).contains("second"))
            })
        };
        assert_eq!(written(&storage), [true, true]);

        // Removed while it is being read: the late answer is not kept.
        store.refresh_account(&gateway);
        store.drive();
        store.remove_extra_account(&gateway);
        gate.open();
        store.drive();
        assert!(store.settings().shown_accounts() == [kiro()]);
        assert!(!store.usage.contains_key(&gateway.id()));
        assert_eq!(written(&storage), [false, false]);
        assert_eq!(store.settings().server_address(&gateway), "");
        store.stop();
    }

    // UsageStoreSchedulingTests.disabledDuringPass
    #[test]
    fn disabled_during_pass() {
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let extra_account = extra(ProviderId::ClaudeCode, "second");
        let program = extra(ProviderId::PulseExtension, "fake");
        let services = FakeServices::new(Arc::new(move |account, _| {
            let reading = live_reading(account.clone(), 0.3);
            gated_reading(Arc::clone(&gate_for_answer), reading)
        }));
        let clock = new_clock();
        let mut settings = StoreSettings::new(vec![
            kiro(),
            cursor(),
            extra_account.clone(),
            program.clone(),
        ])
        .with_extra_account(extra_account.clone())
        .with_extensions(vec![program.clone()]);
        settings.enabled_ids.insert(program.id());
        settings.enabled_ids.insert(extra_account.id());
        let (mut store, storage) = make_store(settings, Arc::clone(&services), clock);
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        store.set_enabled_ids(&[kiro()]);
        gate.open();
        store.drive();
        assert_eq!(
            account_id_set(&services.asks.accounts()),
            HashSet::from(["kiro".to_string(), "cursor".to_string()])
        );
        let diagnostics: HashSet<String> = store.diagnostics.keys().cloned().collect();
        assert_eq!(diagnostics, HashSet::from([kiro().id()]));
        for account in [cursor(), extra_account, program] {
            let mut cache = UsageCache::new(Arc::clone(&storage) as Arc<dyn Storage>);
            assert!(cache.last_reading(&account, base_now()).is_none());
        }
        store.stop();
    }

    // UsageStoreSchedulingTests.disabledThenEnabled
    #[test]
    fn disabled_then_enabled() {
        for full_pass in [true, false] {
            let gate = Gate::new();
            let gate_for_answer = Arc::clone(&gate);
            let services = FakeServices::new(Arc::new(move |account, count| {
                if count == 1 {
                    gated_reading(Arc::clone(&gate_for_answer), live_reading(account, 0.8))
                } else {
                    Box::pin(async move {
                        ProviderUsage::unavailable(account, Unavailability::Unreachable)
                    })
                }
            }));
            let clock = new_clock();
            let settings = StoreSettings::new(vec![kiro(), cursor()]);
            let (mut store, _) = make_store(settings, Arc::clone(&services), clock);
            if full_pass {
                store.refresh(false);
            } else {
                store.refresh_account(&kiro());
            }
            store.drive();
            assert!(services.asks.accounts().contains(&kiro()));
            store.set_enabled(false, &kiro());
            assert!(!store.settings().is_enabled(&kiro()));
            store.set_enabled(true, &kiro());
            gate.open();
            store.drive();
            assert_eq!(services.asks.count(&kiro()), 2);
            assert_eq!(
                store.usage(&kiro()).state,
                State::Unavailable {
                    reason: Unavailability::Unreachable
                }
            );
            store.stop();
        }
    }

    #[test]
    fn expiry_only_does_not_show_the_card_or_observe_a_late_reply() {
        let account = AccountKey::primary(ProviderId::Codex);
        let mut settings = StoreSettings::new(vec![account.clone()]);
        settings.alerts_before_credit_expiry = true;
        let services = FakeServices::immediate_used(0.2);
        let (mut store, _) = make_store(settings, services.clone(), new_clock());
        store.set_card_part(&account, "resetCredits", false);
        store.refresh_codex_reset_credits();
        store.drive();
        assert!(store.codex_reset_credits().is_none());
        let before = services.credits_observed.load(Ordering::SeqCst);
        assert!(before > 0);
        let ask = store.codex_reset_credits_ask;
        store.set_enabled(false, &account);
        store.finish_credit(ask, CodexResetCreditsReading::default());
        assert_eq!(services.credits_observed.load(Ordering::SeqCst), before);
    }

    #[test]
    fn store_reuses_and_forgets_a_banked_peak() {
        let account = AccountKey::primary(ProviderId::DeepSeek);
        let settings = || StoreSettings::new(vec![account.clone()]);
        let services = FakeServices::immediate_used(0.2);
        let (mut store, storage) = make_store(settings(), services.clone(), new_clock());
        store.ringed(balance_reading(account.clone(), 20.0));
        let mut reopened = UsageStore::new(
            settings(),
            services,
            UsageCache::new(storage.clone()),
            new_clock(),
        );
        reopened.set_balance_basis(pulse_providers::BalanceBasis::SinceTopUp, &account);
        let usage = reopened.ringed(balance_reading(account.clone(), 10.0));
        assert_eq!(usage.windows.first().unwrap().used_fraction, 0.5);
        reopened.forget_observations(&account);
        assert!(BalanceBaselines::load(storage).marks.is_empty());
    }

    // UsageStoreSchedulingTests.disabledCodexCredits
    #[test]
    fn disabled_codex_credits() {
        let clock = new_clock();
        let account = AccountKey::primary(ProviderId::Codex);
        let settings = StoreSettings::new(vec![account.clone(), kiro()]).with_panel_visible(false);
        let services = FakeServices::new(Arc::new(move |account, _| {
            ready_reading(live_reading(account, 0.2))
        }));
        let old_gate = Gate::new();
        let replacement_gate = Gate::new();
        let old_gate_answer = Arc::clone(&old_gate);
        let replacement_gate_answer = Arc::clone(&replacement_gate);
        let finished = Arc::new(AtomicUsize::new(0));
        let finished_answer = Arc::clone(&finished);
        services.set_credit_answer(Arc::new(move |number| {
            let gate = if number == 1 {
                Arc::clone(&old_gate_answer)
            } else {
                Arc::clone(&replacement_gate_answer)
            };
            let finished = Arc::clone(&finished_answer);
            Box::pin(async move {
                GateFuture(gate).await;
                finished.fetch_add(1, Ordering::SeqCst);
                CodexResetCreditsReading {
                    summary: CodexResetCredits::Available {
                        count: number as i64,
                        next_expiry: None,
                    },
                    expiring: Some(Vec::new()),
                }
            })
        }));
        let (mut store, _) = make_store(settings, Arc::clone(&services), clock);
        store.set_card_part(&account, "resetCredits", true);
        store.refresh_codex_reset_credits();
        store.drive();
        assert_eq!(services.credit_calls(), 1);
        store.set_enabled(false, &account);
        store.set_enabled(true, &account);
        old_gate.open();
        store.drive();
        assert!(store.codex_reset_credits().is_none());
        assert_eq!(finished.load(Ordering::SeqCst), 1);
        replacement_gate.open();
        store.drive();
        assert_eq!(
            store.codex_reset_credits(),
            Some(&CodexResetCredits::Available {
                count: 2,
                next_expiry: None
            })
        );
        assert!(!store.is_refreshing());
        store.stop();
    }

    // UsageStoreSchedulingTests.sourceSwitch
    #[test]
    fn source_switch() {
        let account = AccountKey::primary(ProviderId::GrokBot);
        let settings = {
            let mut settings = StoreSettings::new(vec![account.clone()]).with_panel_visible(false);
            settings
                .sources
                .insert(account.id(), UsageSource::PulseSignIn);
            settings
        };
        let services = FakeServices::new(Arc::new(move |account, count| {
            if count == 1 {
                ready_reading(live_reading(account, 0.31))
            } else {
                Box::pin(
                    async move { ProviderUsage::unavailable(account, Unavailability::Unreachable) },
                )
            }
        }));
        let clock = new_clock();
        let (mut store, storage) = make_store(settings, Arc::clone(&services), clock);
        store.refresh(false);
        store.drive();
        store.refresh(false);
        store.drive();
        assert_eq!(store.usage(&account).state, State::Stale);
        store.set_source(UsageSource::SavedLogin, &account);
        assert!(store.usage(&account).windows.is_empty());
        assert!(store.diagnostic(&account).is_none());
        store.drive();
        assert!(services.asks.all().len() >= 3);
        assert!(!store.is_refreshing());
        assert_eq!(
            store.usage(&account).state,
            State::Unavailable {
                reason: Unavailability::Unreachable
            }
        );
        let mut cache = UsageCache::new(Arc::clone(&storage) as Arc<dyn Storage>);
        assert!(cache.last_reading(&account, base_now()).is_none());
        store.stop();
    }

    // UsageStoreSchedulingTests.gatewaySwitch
    #[test]
    fn gateway_switch() {
        let primary = AccountKey::primary(ProviderId::NewAPI);
        let moved = extra(ProviderId::NewAPI, "Test");
        let gate = Gate::new();
        let moved_for_answer = moved.clone();
        let gate_for_answer = Arc::clone(&gate);
        let services = FakeServices::new(Arc::new(move |account, count| {
            let amount = if count == 1 {
                100.0
            } else if count == 2 {
                80.0
            } else {
                25.0
            };
            let reading = balance_reading(account.clone(), amount);
            if count == 2 && account == moved_for_answer {
                gated_reading(Arc::clone(&gate_for_answer), reading)
            } else {
                ready_reading(reading)
            }
        }));
        let clock = new_clock();
        let mut settings = StoreSettings::new(vec![primary.clone()]).with_panel_visible(false);
        settings.extras.push(moved.clone());
        settings.enabled_ids.insert(moved.id());
        settings
            .addresses
            .insert(moved.id(), "https://first.example".into());
        let (mut store, storage) = make_store(settings, Arc::clone(&services), clock);
        store.refresh(false);
        store.drive();
        assert_eq!(
            store
                .usage(&moved)
                .windows
                .first()
                .and_then(|w| w.balance_denominator.as_ref())
                .map(|d| d.amount),
            Some(100.0)
        );
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.count(&moved), 2);
        store.set_server_address("https://second.example", &moved);
        store.set_server_address("https://third.example", &moved);
        assert_eq!(store.login_revision(&moved), 2);
        assert_eq!(store.login_revision(&primary), 0);
        assert!(store.diagnostic(&moved).is_none());
        gate.open();
        store.drive();
        assert_eq!(services.asks.count(&moved), 3);
        assert_eq!(services.asks.count(&primary), 2);
        assert_eq!(
            store
                .usage(&moved)
                .windows
                .first()
                .and_then(|w| w.balance_denominator.as_ref())
                .map(|d| d.amount),
            Some(25.0)
        );
        assert_eq!(
            store
                .usage(&primary)
                .windows
                .first()
                .and_then(|w| w.balance_denominator.as_ref())
                .map(|d| d.amount),
            Some(100.0)
        );
        let mut cache = UsageCache::new(Arc::clone(&storage) as Arc<dyn Storage>);
        assert_eq!(
            cache
                .last_reading(&moved, base_now())
                .and_then(|u| u.credit_remaining.map(|c| c.amount)),
            Some(25.0)
        );
        store.stop();
    }

    // UsageStoreSchedulingTests.consoleBalanceChange
    #[test]
    fn console_balance_change() {
        for route in [UsageRoute::Endpoint, UsageRoute::WebSession] {
            let account = AccountKey::primary(ProviderId::DeepSeek);
            let services = FakeServices::new(Arc::new(move |account, count| {
                let amount = if count == 1 { 100.0 } else { 40.0 };
                let mut reading = balance_reading(account, amount);
                reading.origin = Some(if count == 1 {
                    route
                } else {
                    UsageRoute::Endpoint
                });
                ready_reading(reading)
            }));
            let clock = new_clock();
            let settings = StoreSettings::new(vec![account.clone()]).with_panel_visible(false);
            let (mut store, storage) = make_store(settings, Arc::clone(&services), clock);
            store.set_balance_basis(pulse_providers::BalanceBasis::SinceTopUp, &account);
            store.refresh(false);
            store.drive();
            assert_eq!(store.usage(&account).origin, Some(route));
            let mut cache = UsageCache::new(Arc::clone(&storage) as Arc<dyn Storage>);
            assert_eq!(
                cache
                    .last_reading(&account, base_now())
                    .and_then(|u| u.origin),
                Some(route)
            );
            store.console_session_changed(&account);
            assert_eq!(store.login_revision(&account), 1);
            store.drive();
            let window = store
                .usage(&account)
                .windows
                .first()
                .cloned()
                .expect("window");
            let expected_amount = if route == UsageRoute::Endpoint {
                100.0
            } else {
                40.0
            };
            assert_eq!(
                window.balance_denominator.as_ref().map(|d| d.amount),
                Some(expected_amount)
            );
            let expected_used = if route == UsageRoute::Endpoint {
                0.6
            } else {
                0.0
            };
            assert_eq!(window.used_fraction, expected_used);
            store.stop();
        }
    }

    // UsageStoreSchedulingTests.consoleFallbackAfterEdit (scheduling part;
    // alerts and quota history belong to engine-02).
    #[test]
    fn console_fallback_after_edit() {
        let account = AccountKey::primary(ProviderId::OpenCodeGo);
        let services =
            FakeServices::new(Arc::new(move |account, count| match count {
                1 => ready_reading(live_reading(account, 0.8)),
                2 => Box::pin(async move {
                    ProviderUsage::unavailable(account, Unavailability::Unreachable)
                }),
                _ => {
                    let mut reading = live_reading(account, 0.2);
                    reading.origin = Some(UsageRoute::WebSession);
                    ready_reading(reading)
                }
            }));
        let clock = new_clock();
        let settings = StoreSettings::new(vec![account.clone()]).with_panel_visible(false);
        let (mut store, storage) = make_store(settings, Arc::clone(&services), clock);
        store.refresh(false);
        store.drive();
        assert_eq!(store.usage(&account).origin, Some(UsageRoute::Endpoint));
        store.console_session_changed(&account);
        store.drive();
        assert_eq!(store.login_revision(&account), 1);
        assert_eq!(store.usage(&account).origin, Some(UsageRoute::Endpoint));
        assert_eq!(store.usage(&account).state, State::Stale);
        assert_eq!(
            store
                .usage(&account)
                .windows
                .first()
                .map(|w| w.used_fraction),
            Some(0.8)
        );
        store.refresh(false);
        store.drive();
        assert_eq!(store.usage(&account).origin, Some(UsageRoute::WebSession));
        let mut cache = UsageCache::new(Arc::clone(&storage) as Arc<dyn Storage>);
        assert_eq!(
            cache
                .last_reading(&account, base_now())
                .and_then(|u| u.origin),
            Some(UsageRoute::WebSession)
        );
        store.stop();
    }

    // UsageStoreSchedulingTests.consoleEditBeforeFirstReply
    #[test]
    fn console_edit_before_first_reply() {
        for source in [
            UsageSource::ApiKey,
            UsageSource::Automatic,
            UsageSource::BrowserSession,
        ] {
            let account = AccountKey::primary(ProviderId::OpenCodeGo);
            let gate = Gate::new();
            let gate_for_answer = Arc::clone(&gate);
            let services = FakeServices::new(Arc::new(move |account, count| {
                if count == 1 {
                    gated_reading(Arc::clone(&gate_for_answer), live_reading(account, 0.9))
                } else {
                    Box::pin(async move {
                        ProviderUsage::unavailable(account, Unavailability::Unreachable)
                    })
                }
            }));
            let clock = new_clock();
            let storage = Arc::new(MemoryStorage::default());
            let cache = UsageCache::new(Arc::clone(&storage) as Arc<dyn Storage>);
            let mut preloaded = UsageCache::new(Arc::clone(&storage) as Arc<dyn Storage>);
            let _ = preloaded.reconciled(live_reading(account.clone(), 0.3), base_now());
            let mut settings = StoreSettings::new(vec![account.clone()]).with_panel_visible(false);
            if source != UsageSource::Automatic {
                settings.sources.insert(account.id(), source);
            }
            let store_clock = Arc::clone(&clock) as Arc<dyn Clock>;
            let services_trait: Arc<dyn UsageServices> =
                Arc::clone(&services) as Arc<dyn UsageServices>;
            let mut store = UsageStore::new(settings, services_trait, cache, store_clock);
            store.refresh(false);
            store.drive();
            assert_eq!(account_ids(&services.asks.all()), vec![account.id()]);
            store.console_session_changed(&account);
            gate.open();
            store.drive();
            assert_eq!(
                account_ids(&services.asks.all()),
                vec![account.id(), account.id()]
            );
            let expected = if source == UsageSource::ApiKey {
                Some(0.3)
            } else {
                None
            };
            assert_eq!(
                store
                    .usage(&account)
                    .windows
                    .first()
                    .map(|w| w.used_fraction),
                expected
            );
            let mut reopened = UsageCache::new(Arc::clone(&storage) as Arc<dyn Storage>);
            assert_eq!(
                reopened
                    .last_reading(&account, base_now())
                    .and_then(|u| u.windows.first().map(|w| w.used_fraction)),
                expected
            );
            store.stop();
        }
    }

    // UsageStoreSchedulingTests.timerBehindSettings
    #[test]
    fn timer_behind_settings() {
        let program = extra(ProviderId::PulseExtension, "sample");
        let gateway = extra(ProviderId::NewAPI, "Gateway");
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let services = FakeServices::new(Arc::new(move |account, _| {
            gated_reading(Arc::clone(&gate_for_answer), live_reading(account, 0.1))
        }));
        let clock = new_clock();
        let mut settings = StoreSettings::new(vec![kiro(), program.clone()])
            .with_extensions(vec![program.clone()])
            .with_panel_visible(false);
        settings.extras.push(gateway.clone());
        settings.enabled_ids.insert(gateway.id());
        let (mut store, _) = make_store(settings, Arc::clone(&services), clock);
        store.refresh_account(&program);
        store.drive();
        assert_eq!(account_ids(&services.asks.all()), vec![program.id()]);
        store.refresh(true);
        store.drive();
        store.set_balance_budget(Some(20.0), &gateway);
        store.set_balance_budget(Some(30.0), &program);
        gate.open();
        store.drive();
        assert_eq!(services.asks.count(&gateway), 1);
        assert_eq!(services.asks.count(&program), 2);
        assert_eq!(services.asks.count(&kiro()), 1);
        store.refresh(true);
        store.drive();
        assert_eq!(services.asks.count(&gateway), 2);
        assert_eq!(services.asks.count(&program), 3);
        assert_eq!(services.asks.count(&kiro()), 1);
        store.stop();
    }

    // UsageStoreSchedulingTests.scopedChanges
    #[test]
    fn scoped_changes() {
        let deep = AccountKey::primary(ProviderId::DeepSeek);
        let go = AccountKey::primary(ProviderId::OpenCodeGo);
        let services = FakeServices::immediate_used(0.2);
        let clock = new_clock();
        let settings = StoreSettings::new(vec![deep.clone(), kiro()]);
        let (mut store, _) = make_store(settings, Arc::clone(&services), clock);
        store.set_pinned_window(&kiro(), Some("weekly"));
        store.set_panel_visible(false);
        store.set_refresh_interval(Some(300.0));
        store.set_panel_visible(true);
        assert_eq!(store.current_interval(), 300.0);
        assert!(!store.is_refreshing());
        assert!(services.warmed_providers().is_empty());
        assert!(services.loaded().is_empty());
        store.set_enabled(true, &go);
        store.drive();
        assert_eq!(account_ids(&services.asks.all()), vec![go.id()]);
        assert_eq!(services.warmed_providers(), vec![ProviderId::OpenCodeGo]);
        store.set_enabled(false, &go);
        store.set_balance_budget(Some(56.0), &go);
        assert_eq!(services.cleared_providers(), vec![ProviderId::OpenCodeGo]);
        assert!(!store.is_refreshing());
        store.load_api_keys(Some(&deep));
        assert_eq!(
            services.warmed_providers(),
            vec![ProviderId::OpenCodeGo, ProviderId::DeepSeek]
        );
        assert_eq!(
            services.loaded(),
            vec![ProviderId::OpenCodeGo, ProviderId::DeepSeek]
        );
        assert_eq!(account_ids(&services.asks.all()), vec![go.id()]);
        store.stop();
    }

    // UsageStoreSchedulingTests.onlyExtensionRemoved
    #[test]
    fn only_extension_removed() {
        let program = extra(ProviderId::PulseExtension, "example");
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let services = FakeServices::new(Arc::new(move |account, count| {
            if count == 1 {
                gated_reading(Arc::clone(&gate_for_answer), live_reading(account, 0.9))
            } else {
                Box::pin(
                    async move { ProviderUsage::unavailable(account, Unavailability::Unreachable) },
                )
            }
        }));
        let clock = new_clock();
        let settings = StoreSettings::new(vec![program.clone()])
            .with_extensions(vec![program.clone()])
            .with_panel_visible(false);
        let (mut store, _) = make_store(settings, Arc::clone(&services), clock);
        store.refresh(false);
        store.drive();
        assert_eq!(account_ids(&services.asks.all()), vec![program.id()]);
        store.apply_extensions(Vec::new());
        assert!(store.settings().needs_provider_selection());
        store.apply_extensions(vec![program.clone()]);
        gate.open();
        store.drive();
        assert_eq!(
            account_ids(&services.asks.all()),
            vec![program.id(), program.id()]
        );
        assert_eq!(
            store.usage(&program).state,
            State::Unavailable {
                reason: Unavailability::Unreachable
            }
        );
        store.stop();
    }

    // UsageStoreSchedulingTests.queuedSettingsChanges
    #[test]
    fn queued_settings_changes() {
        let deep = AccountKey::primary(ProviderId::DeepSeek);
        let extra_account = extra(ProviderId::Codex, "other");
        let program = extra(ProviderId::PulseExtension, "example");
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let services = FakeServices::new(Arc::new(move |account, _| {
            gated_reading(Arc::clone(&gate_for_answer), live_reading(account, 0.1))
        }));
        let clock = new_clock();
        let mut settings = StoreSettings::new(vec![
            kiro(),
            cursor(),
            deep.clone(),
            extra_account.clone(),
            program.clone(),
        ])
        .with_extra_account(extra_account.clone())
        .with_extensions(vec![program.clone()])
        .with_panel_visible(false);
        settings.enabled_ids.insert(extra_account.id());
        settings.enabled_ids.insert(program.id());
        let (mut store, _) = make_store(settings, Arc::clone(&services), clock);
        store.refresh_account(&kiro());
        store.drive();
        assert_eq!(account_ids(&services.asks.all()), vec!["kiro".to_string()]);
        store.set_balance_budget(Some(50.0), &deep);
        store.set_balance_budget(Some(60.0), &deep);
        store.set_low_balance_alert(Some(5.0), &deep);
        store.set_low_balance_alert(Some(5.0), &cursor());
        store.set_enabled(false, &cursor());
        gate.open();
        store.drive();
        assert_eq!(
            account_ids(&services.asks.all()),
            vec![kiro().id(), deep.id()]
        );
        store.stop();
    }

    // UsageStoreSchedulingTests.queuedTimer
    #[test]
    fn queued_timer() {
        let services = FakeServices::immediate_used(0.2);
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), clock);
        store.refresh(false);
        store.drive();
        store.refresh_account(&kiro());
        store.refresh(true);
        store.drive();
        assert_eq!(
            account_ids(&services.asks.all())[2..].to_vec(),
            vec![kiro().id()]
        );
        store.stop();
    }

    // UsageStoreSchedulingTests.queuedTimerDuringFirstClick
    #[test]
    fn queued_timer_during_first_click() {
        let services = FakeServices::immediate_used(0.2);
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), clock);
        store.refresh_account(&kiro());
        store.refresh(true);
        store.drive();
        assert_eq!(
            account_ids(&services.asks.all()),
            vec![kiro().id(), cursor().id()]
        );
        store.stop();
    }

    #[test]
    fn initial_remedy_distinguishes_profiles_from_hand_written_services() {
        use ProviderId::*;
        for (provider, reason) in [
            (OllamaCloud, Unavailability::OllamaSessionMissing),
            (Qoder, Unavailability::OllamaSessionMissing),
            (XiaomiMiMo, Unavailability::OllamaSessionMissing),
            (StepFun, Unavailability::OllamaSessionMissing),
            (Devin, Unavailability::ApiKeyMissing),
            (Helmcode, Unavailability::SessionMissing),
            (Copilot, Unavailability::NotSignedIn),
        ] {
            assert_eq!(
                initial_state(&AccountKey::primary(provider)).state,
                State::Unavailable { reason }
            );
        }
    }

    // UsageStoreSchedulingTests.replacedLogin (scheduling part; quota history
    // belongs to engine-02).
    #[test]
    fn replaced_login() {
        for full_pass in [true, false] {
            let extra_account = extra(ProviderId::Codex, "second");
            let gate = Gate::new();
            let extra_for_answer = extra_account.clone();
            let gate_for_answer = Arc::clone(&gate);
            let services = FakeServices::new(Arc::new(move |account, count| {
                let reading = live_reading(account.clone(), if count == 1 { 0.8 } else { 0.2 });
                if account == extra_for_answer && count == 1 {
                    gated_reading(Arc::clone(&gate_for_answer), reading)
                } else {
                    ready_reading(reading)
                }
            }));
            let clock = new_clock();
            let settings = StoreSettings::new(vec![kiro(), cursor()])
                .with_extra_account(extra_account.clone());
            let (mut store, _) = make_store(settings, Arc::clone(&services), clock);
            if full_pass {
                store.refresh(false);
            } else {
                store.refresh_account(&extra_account);
            }
            store.drive();
            assert!(services.asks.accounts().contains(&extra_account));
            store.reset_reading(&extra_account);
            assert_eq!(store.login_revision(&extra_account), 1);
            assert!(lock(&services.forgotten).as_slice() == std::slice::from_ref(&extra_account));
            gate.open();
            store.drive();
            assert_eq!(services.asks.count(&extra_account), 2);
            assert!(!store.is_refreshing());
            assert_eq!(
                store
                    .usage(&extra_account)
                    .windows
                    .first()
                    .map(|w| w.used_fraction),
                Some(0.2)
            );
            store.stop();
        }
    }

    // UsageStoreSchedulingTests.passInFlightIsNotDoubled
    #[test]
    fn pass_in_flight_is_not_doubled() {
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let services = FakeServices::new(Arc::new(move |account, count| {
            let reading = live_reading(account, 0.2);
            if count == 1 {
                gated_reading(Arc::clone(&gate_for_answer), reading)
            } else {
                ready_reading(reading)
            }
        }));
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), clock);
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        store.refresh(false);
        store.refresh(false);
        store.refresh(true);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        gate.open();
        store.drive();
        assert_eq!(services.asks.all().len(), 4);
        store.stop();
    }

    // UsageStoreSchedulingTests.accountRefreshWaitsForThePass
    #[test]
    fn account_refresh_waits_for_the_pass() {
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let services = FakeServices::new(Arc::new(move |account, count| {
            let reading = live_reading(account, 0.2);
            if count == 1 {
                gated_reading(Arc::clone(&gate_for_answer), reading)
            } else {
                ready_reading(reading)
            }
        }));
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), clock);
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        store.refresh_account(&kiro());
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        gate.open();
        store.drive();
        assert_eq!(services.asks.all().len(), 3);
        assert_eq!(
            services.asks.all().last().map(AccountKey::id),
            Some(kiro().id())
        );
        store.stop();
    }

    // UsageStoreSchedulingTests.queuedPassSupersedesQueuedAccounts
    #[test]
    fn queued_pass_supersedes_queued_accounts() {
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let services = FakeServices::new(Arc::new(move |account, count| {
            let reading = live_reading(account, 0.2);
            if count == 1 {
                gated_reading(Arc::clone(&gate_for_answer), reading)
            } else {
                ready_reading(reading)
            }
        }));
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), clock);
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        store.refresh_account(&kiro());
        store.refresh(false);
        gate.open();
        store.drive();
        assert_eq!(services.asks.all().len(), 4);
        store.stop();
    }

    // UsageStoreSchedulingTests.insideTheCeiling
    #[test]
    fn inside_the_ceiling() {
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let services = FakeServices::new(Arc::new(move |account, count| {
            let reading = live_reading(account, 0.2);
            if count == 1 {
                gated_reading(Arc::clone(&gate_for_answer), reading)
            } else {
                ready_reading(reading)
            }
        }));
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), Arc::clone(&clock));
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        advance(&clock, 179);
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        gate.open();
        store.drive();
        assert!(!store.is_refreshing());
        store.stop();
    }

    // UsageStoreSchedulingTests.pastTheCeiling
    #[test]
    fn past_the_ceiling() {
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let services = FakeServices::new(Arc::new(move |account, count| {
            if count == 1 {
                gated_reading(Arc::clone(&gate_for_answer), live_reading(account, 0.9))
            } else {
                ready_reading(live_reading(account, 0.1))
            }
        }));
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), Arc::clone(&clock));
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        advance(&clock, 181);
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 4);
        assert!(!store.is_refreshing());
        assert_eq!(
            store
                .usage(&kiro())
                .windows
                .first()
                .map(|w| w.used_fraction),
            Some(0.1)
        );
        gate.open();
        store.drive();
        assert_eq!(
            store
                .usage(&kiro())
                .windows
                .first()
                .map(|w| w.used_fraction),
            Some(0.1)
        );
        assert_eq!(
            store
                .usage(&cursor())
                .windows
                .first()
                .map(|w| w.used_fraction),
            Some(0.1)
        );
        assert!(!store.is_refreshing());
        assert_eq!(services.asks.all().len(), 4);
        store.stop();
    }

    // UsageStoreSchedulingTests.accountRefreshPastTheCeiling
    #[test]
    fn account_refresh_past_the_ceiling() {
        let gate = Gate::new();
        let gate_for_answer = Arc::clone(&gate);
        let services = FakeServices::new(Arc::new(move |account, count| {
            if count == 1 {
                gated_reading(Arc::clone(&gate_for_answer), live_reading(account, 0.9))
            } else {
                ready_reading(live_reading(account, 0.2))
            }
        }));
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), Arc::clone(&clock));
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        advance(&clock, 181);
        store.refresh_account(&kiro());
        store.drive();
        assert_eq!(services.asks.all().len(), 3);
        assert!(!store.is_refreshing());
        assert_eq!(
            store
                .usage(&kiro())
                .windows
                .first()
                .map(|w| w.used_fraction),
            Some(0.2)
        );
        gate.open();
        store.drive();
        assert_eq!(
            store
                .usage(&kiro())
                .windows
                .first()
                .map(|w| w.used_fraction),
            Some(0.2)
        );
        assert_eq!(
            store.usage(&cursor()).state,
            State::Unavailable {
                reason: Unavailability::Loading
            }
        );
        assert!(!store.is_refreshing());
        store.stop();
    }

    // UsageStoreSchedulingTests.dueOnlyIsTheTimers
    #[test]
    fn due_only_is_the_timers() {
        let services = FakeServices::immediate_used(0.2);
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), Arc::clone(&clock));
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        store.refresh(true);
        store.drive();
        assert_eq!(services.asks.all().len(), 2);
        store.refresh(false);
        store.drive();
        assert_eq!(services.asks.all().len(), 4);
        advance(&clock, 1860);
        store.refresh(true);
        store.drive();
        assert_eq!(services.asks.all().len(), 6);
        store.stop();
    }

    // UsageStoreSchedulingTests.adaptiveTimerIsAOneShot
    #[test]
    fn adaptive_timer_is_a_one_shot() {
        assert_eq!(adaptive_refresh::FLOOR, 120.0);
        assert_eq!(adaptive_refresh::CEILING, 1800.0);
        let services = FakeServices::immediate_used(0.2);
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), Arc::clone(&clock));
        assert!(store.timer().is_none());
        store.refresh(false);
        store.drive();
        let timer = store.timer().expect("timer");
        assert!(timer.is_valid());
        assert_eq!(timer.time_interval(), 0.0);
        assert!(!timer.is_repeating());
        let wait = (timer.fire_date() - clock.now()).as_seconds_f64();
        assert!(wait > adaptive_refresh::FLOOR - 5.0);
        assert!(wait <= adaptive_refresh::CEILING);
        assert!(
            (adaptive_refresh::FLOOR..=adaptive_refresh::CEILING)
                .contains(&store.current_interval())
        );
        store.refresh(false);
        store.drive();
        let next = store.timer().expect("new timer");
        assert!(next.id != timer.id);
        assert!(!timer.is_valid());
        assert!(next.is_valid());
        store.stop();
    }

    // Virtual clock: one-shot timer fires once, stop cancels it, and unwatched
    // providers back off to their five-minute ceiling.
    #[test]
    fn timer_fires_once_cancels_and_backs_off() {
        let services = FakeServices::immediate_used(0.2);
        let clock = new_clock();
        let (mut store, _) = make_kc_store(Arc::clone(&services), Arc::clone(&clock));
        store.refresh(false);
        store.drive();
        let timer = store.timer().expect("timer");
        assert!(timer.is_valid());
        let wait = (timer.fire_date() - clock.now()).as_seconds_f64();
        assert!(wait > 0.0);
        assert!(!tick_after(&mut store, &clock, (wait - 1.0) as i64));
        assert!(tick_after(&mut store, &clock, 1));
        assert!(!timer.is_valid());
        store.drive();
        let next = store.timer().expect("timer");
        assert!(next.is_valid());
        assert!(next.id != timer.id);
        store.stop();
        assert!(store.timer().is_none());
        assert!(!next.is_valid());
        let before = services.asks.all().len();
        assert!(!tick_after(&mut store, &clock, 3600));
        store.drive();
        assert_eq!(services.asks.all().len(), before);

        let deep = AccountKey::primary(ProviderId::DeepSeek);
        let services = FakeServices::immediate_used(0.2);
        let clock = new_clock();
        let settings = StoreSettings::new(vec![deep.clone()]);
        let (mut store, _) = make_store(settings, Arc::clone(&services), Arc::clone(&clock));
        store.refresh(false);
        store.drive();
        advance(&clock, 6 * 3600);
        store.refresh(false);
        store.drive();
        let timer = store.timer().expect("timer");
        let wait_seconds = (timer.fire_date() - clock.now()).as_seconds_f64();
        assert_eq!(wait_seconds, adaptive_refresh::UNWATCHED_CEILING);
        assert!(wait_seconds < adaptive_refresh::CEILING);
        store.stop();
    }

    // RefreshPacingTests.onlyUnwatchableProvidersAreUnwatched
    #[test]
    fn only_unwatchable_providers_are_unwatched() {
        use ProviderId::*;
        let unwatched: HashSet<ProviderId> =
            HashSet::from([DeepSeek, CommandCode, Sub2api, NewAPI, V2ex]);
        let handwritten = [
            ClaudeCode,
            Codex,
            Kiro,
            Antigravity,
            Cursor,
            OpenCodeGo,
            KimiCode,
            OllamaCloud,
            Zai,
            GlmCoding,
            Minimax,
            Copilot,
            Grok,
            GrokBot,
            Volcengine,
            CommandCode,
            DeepSeek,
            Devin,
            XiaomiMiMo,
            Sub2api,
            NewAPI,
            V2ex,
            Qoder,
            StepFun,
            PulseExtension,
        ];
        for provider in handwritten {
            assert_eq!(
                spending_is_watched_locally(provider),
                !unwatched.contains(&provider),
                "{}",
                provider.raw()
            );
        }
        assert!(spending_is_watched_locally(ClaudeCode));
        for provider in ProviderId::ALL {
            if !handwritten.contains(provider) {
                if let Some(meta) = pulse_providers::registry::lookup(*provider) {
                    assert_eq!(
                        spending_is_watched_locally(*provider),
                        meta.meta().watches_local_spending(),
                        "{}",
                        provider.raw()
                    );
                }
            }
        }
    }
}

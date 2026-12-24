//! Alert rules: what one reading says, and the memory of what was already said.
use crate::reset_reminders::{
    HeldResetCredits, ResetCredit, ResetDeadline, ResetReminder, ResetReminderMemory,
    ResetReminderRule,
};
use crate::{AccountKey, CreditAmount, Instant, ProviderUsage, State, Unavailability, UsageWindow};
use chrono::TimeDelta;
use pulse_platform::Storage;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlertThreshold {
    #[default]
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "seventyFive")]
    SeventyFive,
    #[serde(rename = "eighty")]
    Eighty,
    #[serde(rename = "ninety")]
    Ninety,
    #[serde(rename = "ninetyFive")]
    NinetyFive,
}

impl AlertThreshold {
    pub fn value(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::SeventyFive => 75,
            Self::Eighty => 80,
            Self::Ninety => 90,
            Self::NinetyFive => 95,
        }
    }

    /// None for a percentage that is not one of the steps.
    pub fn from_percent(percent: u8) -> Option<Self> {
        [
            Self::Off,
            Self::SeventyFive,
            Self::Eighty,
            Self::Ninety,
            Self::NinetyFive,
        ]
        .into_iter()
        .find(|step| step.value() == i32::from(percent))
    }

    pub fn percent(self) -> Option<i32> {
        match self {
            Self::Off => None,
            other => Some(other.value()),
        }
    }
}

#[derive(Clone, PartialEq)]
pub enum AlertKind {
    Approaching { percent: i32 },
    Spent,
    Reset,
    LowBalance { remaining: CreditAmount },
    Unreadable(Option<Unavailability>),
}

impl std::fmt::Debug for AlertKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Approaching { percent } => write!(f, "Approaching {{ percent: {percent} }}"),
            Self::Spent => f.write_str("Spent"),
            Self::Reset => f.write_str("Reset"),
            Self::LowBalance { remaining } => write!(
                f,
                "LowBalance {{ amount: {:?}, currency: {:?} }}",
                remaining.amount, remaining.currency
            ),
            Self::Unreadable(reason) => write!(f, "Unreadable({reason:?})"),
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct UsageAlert {
    pub account: AccountKey,
    pub kind: AlertKind,
    pub window: Option<UsageWindow>,
}

impl UsageAlert {
    pub fn identifier(&self) -> String {
        let limit = self.window.as_ref().map_or("-", |w| w.id.as_str());
        let what = match &self.kind {
            AlertKind::Approaching { percent } => format!("approaching-{percent}"),
            AlertKind::Spent => "spent".into(),
            AlertKind::Reset => {
                let at = self
                    .window
                    .as_ref()
                    .and_then(|w| w.resets_at)
                    .map(|d| d.timestamp())
                    .unwrap_or(0);
                format!("reset-{at}")
            }
            AlertKind::LowBalance { .. } => "low-balance".into(),
            AlertKind::Unreadable(_) => "unreadable".into(),
        };
        format!("{}|{}|{}", self.account.id(), limit, what)
    }
}

impl std::fmt::Debug for UsageAlert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UsageAlert")
            .field("account", &self.account.id())
            .field("kind", &self.kind)
            .field("window", &self.window.as_ref().map(|w| w.id.as_str()))
            .finish()
    }
}

pub const FAILURES_BEFORE_SAYING: i32 = 3;
pub const STALENESS_BEFORE_SAYING_SECONDS: i64 = 1800;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertWindow {
    #[serde(default)]
    pub announced: i32,
    #[serde(default)]
    pub fraction: f64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "optional_swift_date"
    )]
    pub resets_at: Option<Instant>,
    #[serde(default, rename = "cycleID", skip_serializing_if = "Option::is_none")]
    pub cycle_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertAccount {
    #[serde(default)]
    pub windows: BTreeMap<String, AlertWindow>,
    #[serde(default)]
    pub failures: i32,
    #[serde(default)]
    pub reported_failure: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_balance_warned_for: Option<f64>,
}

mod optional_swift_date {
    use crate::Instant;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        at: &Option<Instant>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match at {
            Some(at) => crate::swift_date::serialize(at, serializer),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Instant>, D::Error> {
        let value = Option::<f64>::deserialize(deserializer)?;
        match value {
            Some(at) => crate::swift_date::unix(at + 978_307_200.)
                .map(Some)
                .ok_or_else(|| serde::de::Error::custom("date out of range")),
            None => Ok(None),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AlertMemory {
    #[serde(default)]
    pub accounts: BTreeMap<String, AlertAccount>,
}

impl AlertMemory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_json(bytes: &[u8]) -> Self {
        serde_json::from_slice(bytes).unwrap_or_default()
    }

    pub fn to_json(&self) -> Option<Vec<u8>> {
        serde_json::to_vec(self).ok()
    }

    pub fn forget(&mut self, account: &AccountKey) {
        self.accounts.remove(&account.id());
    }

    #[allow(clippy::too_many_arguments)]
    pub fn alerts(
        &mut self,
        reading: &ProviderUsage,
        raw_state: State,
        account: &AccountKey,
        threshold: AlertThreshold,
        announces_reset: bool,
        announces_failure: bool,
        low_balance: Option<f64>,
        stale_means_failure: bool,
        now: Instant,
    ) -> Vec<UsageAlert> {
        let mut record = self
            .accounts
            .get(&account.id())
            .cloned()
            .unwrap_or_default();
        let mut produced = Vec::new();

        let count_failure = |record: &mut AlertAccount,
                             produced: &mut Vec<UsageAlert>,
                             reason: Option<Unavailability>| {
            record.failures += 1;
            if announces_failure
                && record.failures >= FAILURES_BEFORE_SAYING
                && !record.reported_failure
            {
                record.reported_failure = true;
                produced.push(UsageAlert {
                    account: account.clone(),
                    kind: AlertKind::Unreadable(reason),
                    window: None,
                });
            }
        };
        let succeeded = |record: &mut AlertAccount| {
            record.failures = 0;
            record.reported_failure = false;
        };

        match raw_state {
            State::Live => succeeded(&mut record),
            State::Stale => {
                if stale_means_failure
                    && reading.observed_at.is_some_and(|observed_at| {
                        seconds(now - observed_at) > STALENESS_BEFORE_SAYING_SECONDS as f64
                    })
                {
                    count_failure(&mut record, &mut produced, None);
                }
            }
            State::Unavailable { reason } => match Self::standing(reason) {
                Standing::Failure => {
                    let fresh_stale = matches!(reading.state, State::Stale)
                        && reading.observed_at.is_some_and(|observed_at| {
                            seconds(now - observed_at) <= STALENESS_BEFORE_SAYING_SECONDS as f64
                        });
                    if !fresh_stale {
                        count_failure(&mut record, &mut produced, Some(reason));
                    }
                }
                Standing::Answered => succeeded(&mut record),
                Standing::Neutral => {}
            },
        }

        if let Some(low) = low_balance {
            if matches!(raw_state, State::Live)
                && matches!(reading.state, State::Live)
                && reading.has_balance
            {
                if let Some(remaining) = &reading.credit_remaining {
                    if remaining.amount < low {
                        if record.low_balance_warned_for != Some(low) {
                            record.low_balance_warned_for = Some(low);
                            produced.push(UsageAlert {
                                account: account.clone(),
                                kind: AlertKind::LowBalance {
                                    remaining: remaining.clone(),
                                },
                                window: None,
                            });
                        }
                    } else {
                        record.low_balance_warned_for = None;
                    }
                }
            }
        }

        let limits_apply = matches!(raw_state, State::Live)
            && matches!(reading.state, State::Live)
            && threshold != AlertThreshold::Off
            && reading
                .observed_at
                .is_some_and(|observed_at| seconds(now - observed_at) <= 24. * 3600.);
        if !limits_apply {
            self.accounts.insert(account.id(), record);
            return produced;
        }

        let current_windows = reading
            .current(now)
            .map(|current| current.windows)
            .unwrap_or_default();
        for window in &current_windows {
            let seen = record.windows.get(&window.id).cloned();
            let mut memory = seen.clone().unwrap_or_default();
            if let (Some(cycle), Some(previous)) = (
                &window.cycle_id,
                seen.as_ref().and_then(|w| w.cycle_id.as_ref()),
            ) {
                if cycle != previous {
                    memory.announced = 0;
                }
            } else if let Some(seen) = &seen {
                let unambiguous = window.has_turned_over(seen.fraction, seen.resets_at);
                if unambiguous {
                    if announces_reset && seen.announced > 0 {
                        produced.push(UsageAlert {
                            account: account.clone(),
                            kind: AlertKind::Reset,
                            window: Some(window.clone()),
                        });
                    }
                    memory.announced = 0;
                }
            }

            if let Some(step) = Self::step(window, threshold) {
                if step > memory.announced {
                    memory.announced = step;
                    produced.push(UsageAlert {
                        account: account.clone(),
                        kind: if step >= 100 {
                            AlertKind::Spent
                        } else {
                            AlertKind::Approaching { percent: step }
                        },
                        window: Some(window.clone()),
                    });
                }
            }
            memory.fraction = window.used_fraction;
            memory.resets_at = window.resets_at;
            if let Some(cycle) = &window.cycle_id {
                memory.cycle_id = Some(cycle.clone());
            }
            record.windows.insert(window.id.clone(), memory);
        }
        self.accounts.insert(account.id(), record);
        produced
    }

    pub fn step(window: &UsageWindow, threshold: AlertThreshold) -> Option<i32> {
        let floor = (window.used_fraction * 100.).floor();
        let reached = if window.is_exhausted {
            100.
        } else if window.full_means_spent() {
            floor
        } else {
            floor.min(99.)
        };
        if reached >= 100. {
            return Some(100);
        }
        if let Some(percent) = threshold.percent() {
            if reached >= percent as f64 {
                return Some(percent);
            }
        }
        None
    }

    pub fn standing(reason: Unavailability) -> Standing {
        match reason {
            Unavailability::ClaudeLoginExpired
            | Unavailability::ClaudeDesktopKeyRefused
            | Unavailability::ClaudeDesktopSessionExpired
            | Unavailability::CursorLoginExpired
            | Unavailability::CursorKeyRefused
            | Unavailability::GrokLoginExpired
            | Unavailability::SignedOut
            | Unavailability::ApiKeyRefused
            | Unavailability::OllamaSessionExpired
            | Unavailability::OllamaPageChanged
            | Unavailability::XiaomiSessionExpired
            | Unavailability::QoderSessionExpired
            | Unavailability::StepFunSessionExpired
            | Unavailability::Unreachable
            | Unavailability::UnreadableReply
            | Unavailability::RateLimited
            | Unavailability::ServerError
            | Unavailability::CodexServerFailed
            | Unavailability::ExtensionTimedOut
            | Unavailability::ExtensionFailed
            | Unavailability::ExtensionSignedOut
            | Unavailability::SessionExpired
            | Unavailability::LocalLoginExpired => Standing::Failure,

            Unavailability::NoLimitsReported
            | Unavailability::GrokBotNotIncluded
            | Unavailability::ZaiNoCodingPlan
            | Unavailability::XiaomiNoCodingPlan
            | Unavailability::QoderNoCredits
            | Unavailability::StepFunNoPlan
            | Unavailability::NoPlan => Standing::Answered,

            Unavailability::Loading
            | Unavailability::NotConnected
            | Unavailability::AwaitingResponse
            | Unavailability::SignInRequired
            | Unavailability::ClaudeSignInRequired
            | Unavailability::ClaudeDesktopNotSignedIn
            | Unavailability::CodexNotInstalled
            | Unavailability::KiroNotInstalled
            | Unavailability::KiroVersionUnsupported
            | Unavailability::KiroSignInRequired
            | Unavailability::AntigravityNotRunning
            | Unavailability::AntigravityNotAnswering
            | Unavailability::CursorSignInRequired
            | Unavailability::GrokSignInRequired
            | Unavailability::NotSignedIn
            | Unavailability::OllamaSessionMissing
            | Unavailability::XiaomiSessionMissing
            | Unavailability::QoderSessionMissing
            | Unavailability::StepFunSessionMissing
            | Unavailability::ApiKeyMissing
            | Unavailability::VolcengineCLIMissing
            | Unavailability::AntigravityCLIMissing
            | Unavailability::AntigravityCLIOutdated
            | Unavailability::AntigravityCLIOutdatedOnWindows
            | Unavailability::VolcengineSignInRequired
            | Unavailability::ExtensionMissing
            | Unavailability::SystemProxyOff
            | Unavailability::SessionMissing
            | Unavailability::LocalLoginMissing
            | Unavailability::LocalAppMissing
            | Unavailability::LocalAppClosed
            | Unavailability::LocalAppNotRunning
            | Unavailability::LocalQuotaUnsaved
            | Unavailability::DevinAppMissing
            | Unavailability::DevinPlanUnread
            | Unavailability::DevinOrganizationMissing
            | Unavailability::ServerAddressMissing
            | Unavailability::ServerAddressRefused => Standing::Neutral,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Failure,
    Answered,
    Neutral,
}

pub fn reports_only_when_used(route: crate::UsageSource, account: &AccountKey) -> bool {
    account.provider == crate::ProviderId::ClaudeCode
        && account.is_primary()
        && matches!(
            route,
            crate::UsageSource::Automatic | crate::UsageSource::Tooling
        )
}

pub fn stale_means_failure(
    route: crate::UsageSource,
    raw: &ProviderUsage,
    account: &AccountKey,
) -> bool {
    !reports_only_when_used(route, account) && raw.origin != Some(crate::UsageRoute::AppCache)
}

fn seconds(d: TimeDelta) -> f64 {
    d.num_milliseconds() as f64 / 1000.
}

pub const ALERTS_FILE: &str = "alerts.json";
pub const REMINDERS_FILE: &str = "reset-reminders.json";

#[derive(Clone, Debug)]
pub struct AlertSettings {
    pub threshold: AlertThreshold,
    pub announces_reset: bool,
    pub announces_failure: bool,
    pub low_balance: Option<f64>,
    pub alerts_before_weekly_reset: bool,
    pub alerts_before_credit_expiry: bool,
    pub shown_accounts: BTreeSet<String>,
}

impl Default for AlertSettings {
    fn default() -> Self {
        Self {
            threshold: AlertThreshold::Off,
            announces_reset: false,
            announces_failure: false,
            low_balance: None,
            alerts_before_weekly_reset: false,
            alerts_before_credit_expiry: false,
            shown_accounts: BTreeSet::new(),
        }
    }
}

impl AlertSettings {
    /// Whether a reading is judged at all. The reminders before a deadline
    /// have their own memory and are not counted here.
    pub fn wants_usage_alerts(&self) -> bool {
        self.threshold != AlertThreshold::Off
            || self.announces_reset
            || self.announces_failure
            || self.low_balance.is_some()
    }
}

/// Decides what is worth saying and remembers through `Storage` what was
/// said. It never formats text and posts nothing: whoever asks does both.
#[derive(Clone, Default)]
pub struct UsageAlerts {
    pub memory: AlertMemory,
    pub reminders: ResetReminderMemory,
    pub held_credits: HeldResetCredits,
    pub weekly_readings: BTreeMap<String, ProviderUsage>,
}

impl UsageAlerts {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load(storage: &dyn Storage) -> Self {
        let memory = storage
            .load(ALERTS_FILE)
            .map(|bytes| AlertMemory::from_json(&bytes))
            .unwrap_or_default();
        let reminders = storage
            .load(REMINDERS_FILE)
            .map(|bytes| ResetReminderMemory::from_json(&bytes))
            .unwrap_or_default();
        Self {
            memory,
            reminders,
            held_credits: HeldResetCredits::new(),
            weekly_readings: BTreeMap::new(),
        }
    }

    pub fn forget(&mut self, account: &AccountKey, storage: &dyn Storage) {
        let before = self.memory.clone();
        self.memory.forget(account);
        if self.memory != before {
            if let Some(bytes) = self.memory.to_json() {
                storage.save(ALERTS_FILE, Some(bytes));
            }
        }
        self.weekly_readings.remove(&account.id());
        self.held_credits.forget(account);

        let before_reminders = self.reminders.clone();
        self.reminders.forget(account);
        if self.reminders != before_reminders {
            if let Some(bytes) = self.reminders.to_json() {
                storage.save(REMINDERS_FILE, Some(bytes));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn observe(
        &mut self,
        storage: &dyn Storage,
        reading: &ProviderUsage,
        raw: &ProviderUsage,
        account: &AccountKey,
        route: crate::UsageSource,
        settings: &AlertSettings,
        now: Instant,
    ) -> Vec<UsageAlert> {
        // Held whatever is switched on, so that switching the reminder on can
        // judge the reading already in hand.
        if ResetReminderRule::is_weekly_provider(account.provider) {
            let held = ResetReminderRule::held_weekly(
                self.weekly_readings.get(&account.id()).cloned(),
                reading,
                raw,
            );
            if let Some(held) = held {
                self.weekly_readings.insert(account.id(), held);
            } else {
                self.weekly_readings.remove(&account.id());
            }
        }
        // Nothing is counted or written for what nobody switched on.
        if !settings.wants_usage_alerts() {
            return vec![];
        }

        let before = self.memory.clone();
        let alerts = self.memory.alerts(
            reading,
            raw.state,
            account,
            settings.threshold,
            settings.announces_reset,
            settings.announces_failure,
            settings.low_balance,
            stale_means_failure(route, raw, account),
            now,
        );
        if self.memory != before {
            if let Some(bytes) = self.memory.to_json() {
                storage.save(ALERTS_FILE, Some(bytes));
            }
        }
        alerts
    }

    pub fn observe_reset_credits(
        &mut self,
        credits: Option<&[ResetCredit]>,
        account: &AccountKey,
        read_at: Instant,
        settings: &AlertSettings,
    ) {
        self.held_credits
            .reminder(settings.alerts_before_credit_expiry, read_at);
        self.held_credits.record(credits, account, read_at);
    }

    /// What is due now before a weekly reset or a credit's expiry. Asked
    /// often, since the marks do not wait for a refresh.
    pub fn consider_reminders(
        &mut self,
        storage: &dyn Storage,
        settings: &AlertSettings,
        now: Instant,
    ) -> Vec<ResetReminder> {
        let weekly = settings.alerts_before_weekly_reset;
        let credits = settings.alerts_before_credit_expiry;
        self.held_credits.reminder(credits, now);
        if !weekly && !credits {
            return vec![];
        }
        let mut deadlines: Vec<ResetDeadline> = Vec::new();
        if weekly {
            for (id, reading) in &self.weekly_readings {
                if settings.shown_accounts.contains(id) {
                    if let Some(deadline) = ResetReminderRule::weekly_deadline(reading, now) {
                        deadlines.push(deadline);
                    }
                }
            }
        }
        if credits {
            deadlines.extend(self.held_credits.deadlines(&settings.shown_accounts, now));
        }
        deadlines.sort_by_key(|deadline| deadline.key());
        let before = self.reminders.clone();
        let due = self.reminders.reminders(&deadlines, now);
        if self.reminders != before {
            if let Some(bytes) = self.reminders.to_json() {
                storage.save(REMINDERS_FILE, Some(bytes));
            }
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, UsageRoute,
        UsageSource, UsageWindow,
    };
    use chrono::TimeDelta;
    use pulse_platform::replay::offline;

    fn utc_now() -> Instant {
        Instant::from_timestamp(1_800_000_000, 0).unwrap()
    }

    // DimAgentReviewTests.newGrant / legacyGrant / signedOut and
    // DimAgentTests.pooledExpiry / alertsAfterExpiry across engine boundaries.
    #[test]
    fn dim_agent_grants_survive_restarts_and_expire_without_an_alert() {
        use crate::usage_cache::UsageCache;
        let now = Instant::from_timestamp(1_793_059_200, 0).unwrap();
        let expiry = now + TimeDelta::seconds(60);
        let account = AccountKey::primary(ProviderId::DimAgent);
        let env = offline("/home/user".into(), now);
        let mut cache = UsageCache::new(env.storage.clone());
        let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(now));
        let mut grant = UsageWindow::new("dimagent.subscription", Kind::PlanCredits, 0.95, 0, None);
        grant.next_expiry = Some(crate::Expiry {
            amount: 5.0,
            at: expiry,
            covers_remainder: Some(true),
            lots: None,
            total_amount: None,
        });
        usage.windows.push(grant);
        let alerts = |memory: &mut AlertMemory, usage: &ProviderUsage, at| {
            kinds(&memory.alerts(
                usage,
                State::Live,
                &account,
                AlertThreshold::Ninety,
                false,
                false,
                None,
                true,
                at,
            ))
        };
        let restart = |m: &AlertMemory| AlertMemory::from_json(&m.to_json().unwrap());
        let mut memory = AlertMemory::new();
        let warning = [AlertKind::Approaching { percent: 90 }];
        assert_eq!(alerts(&mut memory, &usage, now), warning);
        memory = restart(&memory);
        let legacy = usage.clone();
        usage.windows[0].cycle_id = Some("grant-1".into());
        for reading in [&usage, &legacy, &usage] {
            assert!(alerts(&mut memory, reading, now).is_empty());
        }
        assert_eq!(
            alerts(
                &mut AlertMemory::new(),
                &usage,
                expiry - TimeDelta::seconds(1)
            ),
            warning
        );
        assert!(alerts(&mut AlertMemory::new(), &usage, expiry).is_empty());
        for provider in [ProviderId::Qoder, ProviderId::ClinePass] {
            let mut pooled = usage.clone();
            pooled.account = AccountKey::primary(provider);
            assert_eq!(pooled.current(expiry).unwrap().windows.len(), 1);
        }
        cache.reconciled(usage.clone(), now);
        let failure = |reason| ProviderUsage::unavailable(account.clone(), reason);
        assert_eq!(
            cache
                .reconciled(failure(Unavailability::Unreachable), now)
                .state,
            State::Stale
        );
        assert!(
            cache
                .reconciled(failure(Unavailability::LocalLoginMissing), now)
                .windows
                .is_empty()
        );
        let next = expiry + TimeDelta::seconds(1);
        usage.observed_at = Some(next);
        usage.windows[0].cycle_id = Some("grant-2".into());
        usage.windows[0].next_expiry.as_mut().unwrap().at = expiry + TimeDelta::days(1);
        usage.windows[0].used_fraction = 0.1;
        assert!(alerts(&mut memory, &usage, next).is_empty());
        memory = restart(&memory);
        usage.windows[0].used_fraction = 0.95;
        cache.reconciled(usage, next);
        let restored = UsageCache::new(env.storage.clone())
            .last_reading(&account, next)
            .unwrap();
        assert_eq!(restored.windows[0].cycle_id.as_deref(), Some("grant-2"));
        let live = ProviderUsage {
            state: State::Live,
            is_cached: false,
            ..restored
        };
        assert_eq!(alerts(&mut memory, &live, next), warning);
        assert!(alerts(&mut restart(&memory), &live, next).is_empty());
    }

    fn window(used: f64, resets_at: Option<Instant>, exhausted: bool) -> UsageWindow {
        UsageWindow {
            is_exhausted: exhausted,
            ..UsageWindow::new("weekly", Kind::Weekly, used, 7 * 86_400, resets_at)
        }
    }

    fn live_usage(windows: Vec<UsageWindow>, at: Instant) -> ProviderUsage {
        let mut usage = ProviderUsage::new(
            AccountKey::primary(ProviderId::ClaudeCode),
            State::Live,
            Some(at),
        );
        usage.windows = windows;
        usage
    }

    fn balance(amount: f64, state: State) -> ProviderUsage {
        let mut usage = ProviderUsage::new(
            AccountKey::primary(ProviderId::ClaudeCode),
            state,
            Some(utc_now()),
        );
        usage.has_balance = true;
        usage.credit_remaining = Some(CreditAmount {
            amount,
            currency: "CNY".into(),
        });
        usage
    }

    fn unavailable(reason: Unavailability) -> ProviderUsage {
        ProviderUsage::unavailable(AccountKey::primary(ProviderId::ClaudeCode), reason)
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        memory: &mut AlertMemory,
        reading: &ProviderUsage,
        raw_state: State,
        threshold: AlertThreshold,
        announces_reset: bool,
        announces_failure: bool,
        stale_means_failure: bool,
        low_balance: Option<f64>,
        now: Instant,
    ) -> Vec<UsageAlert> {
        memory.alerts(
            reading,
            raw_state,
            &AccountKey::primary(ProviderId::ClaudeCode),
            threshold,
            announces_reset,
            announces_failure,
            low_balance,
            stale_means_failure,
            now,
        )
    }

    fn kinds(alerts: &[UsageAlert]) -> Vec<AlertKind> {
        alerts.iter().map(|a| a.kind.clone()).collect()
    }

    fn run_default(
        memory: &mut AlertMemory,
        reading: &ProviderUsage,
        low_balance: Option<f64>,
    ) -> Vec<UsageAlert> {
        let raw = reading.state;
        run(
            memory,
            reading,
            raw,
            AlertThreshold::Ninety,
            true,
            true,
            true,
            low_balance,
            utc_now(),
        )
    }

    // AlertMemoryTests.lowBalanceIsSaidOnce and related low-balance tests.
    #[test]
    fn low_balance_rules() {
        let mut memory = AlertMemory::new();
        let first = run_default(&mut memory, &balance(9.40, State::Live), Some(20.));
        assert_eq!(
            kinds(&first),
            vec![AlertKind::LowBalance {
                remaining: CreditAmount {
                    amount: 9.40,
                    currency: "CNY".into()
                }
            }]
        );
        assert!(run_default(&mut memory, &balance(8., State::Live), Some(20.)).is_empty());
        assert!(run_default(&mut memory, &balance(0.5, State::Live), Some(20.)).is_empty());
        let mut healthy = AlertMemory::new();
        assert!(run_default(&mut healthy, &balance(50., State::Live), Some(20.)).is_empty());
        let mut topped = AlertMemory::new();
        assert_eq!(
            run_default(&mut topped, &balance(9.40, State::Live), Some(20.)).len(),
            1
        );
        assert!(run_default(&mut topped, &balance(100., State::Live), Some(20.)).is_empty());
        assert_eq!(
            run_default(&mut topped, &balance(5., State::Live), Some(20.)).len(),
            1
        );
        let mut moved = AlertMemory::new();
        assert_eq!(
            run_default(&mut moved, &balance(9.40, State::Live), Some(10.)).len(),
            1
        );
        assert!(run_default(&mut moved, &balance(9.40, State::Live), Some(10.)).is_empty());
        assert_eq!(
            run_default(&mut moved, &balance(9.40, State::Live), Some(50.)).len(),
            1
        );
        let mut none = AlertMemory::new();
        assert!(run_default(&mut none, &balance(0.01, State::Live), None).is_empty());
        let mut stale = AlertMemory::new();
        let banked = balance(9.40, State::Stale);
        assert!(run_default(&mut stale, &banked, Some(20.)).is_empty());
        let mut prosaic = AlertMemory::new();
        let mut unlimited = live_usage(vec![], utc_now());
        unlimited.has_balance = false;
        assert!(run_default(&mut prosaic, &unlimited, Some(20.)).is_empty());
    }

    fn balance_window(used: f64) -> UsageWindow {
        UsageWindow {
            reports_length: false,
            estimate: Some(crate::Estimate::SinceTopUp),
            ..UsageWindow::new("balance", Kind::Balance, used, 30 * 86_400, None)
        }
    }

    fn balance_reading(used: f64) -> ProviderUsage {
        let mut usage = live_usage(vec![balance_window(used)], utc_now());
        usage.has_balance = true;
        usage
    }

    // AlertMemoryTests.aBalanceNeverResets / aClampedBalanceIsNotSpent
    #[test]
    fn balance_window_rules() {
        let mut memory = AlertMemory::new();
        assert_eq!(
            kinds(&run_default(&mut memory, &balance_reading(0.90), None)),
            vec![AlertKind::Approaching { percent: 90 }]
        );
        let after = run_default(&mut memory, &balance_reading(0.167), None);
        assert!(!after.iter().any(|a| a.kind == AlertKind::Reset));
        assert!(after.is_empty());
        let mut clamped = AlertMemory::new();
        let alerts = run_default(&mut clamped, &balance_reading(1.), None);
        assert!(!alerts.iter().any(|a| a.kind == AlertKind::Spent));
        assert_eq!(kinds(&alerts), vec![AlertKind::Approaching { percent: 90 }]);
        let mut exhausted = AlertMemory::new();
        let mut win = balance_window(1.);
        win.is_exhausted = true;
        let reading = live_usage(vec![win], utc_now());
        assert!(
            run_default(&mut exhausted, &reading, None)
                .iter()
                .any(|a| a.kind == AlertKind::Spent)
        );
    }

    // AlertMemoryTests first sightings, crossing, threshold, reset rules.
    #[test]
    fn limit_threshold_rules() {
        let mut memory = AlertMemory::new();
        let first = run_default(
            &mut memory,
            &live_usage(vec![window(0.93, None, false)], utc_now()),
            None,
        );
        assert_eq!(kinds(&first), vec![AlertKind::Approaching { percent: 90 }]);
        assert!(
            run_default(
                &mut memory,
                &live_usage(vec![window(0.94, None, false)], utc_now()),
                None
            )
            .is_empty()
        );
        let mut under = AlertMemory::new();
        assert!(
            run_default(
                &mut under,
                &live_usage(vec![window(0.42, None, false)], utc_now()),
                None
            )
            .is_empty()
        );
        let mut crossing = AlertMemory::new();
        assert!(
            run_default(
                &mut crossing,
                &live_usage(vec![window(0.80, None, false)], utc_now()),
                None
            )
            .is_empty()
        );
        assert_eq!(
            kinds(&run_default(
                &mut crossing,
                &live_usage(vec![window(0.91, None, false)], utc_now()),
                None
            )),
            vec![AlertKind::Approaching { percent: 90 }]
        );
        let mut off = AlertMemory::new();
        assert!(
            run(
                &mut off,
                &live_usage(vec![window(1., None, true)], utc_now()),
                State::Live,
                AlertThreshold::Off,
                true,
                true,
                true,
                None,
                utc_now()
            )
            .is_empty()
        );
        let mut lowered = AlertMemory::new();
        let reading = live_usage(vec![window(0.80, None, false)], utc_now());
        assert!(
            run(
                &mut lowered,
                &reading,
                State::Live,
                AlertThreshold::Ninety,
                true,
                true,
                true,
                None,
                utc_now()
            )
            .is_empty()
        );
        assert_eq!(
            kinds(&run(
                &mut lowered,
                &reading,
                State::Live,
                AlertThreshold::SeventyFive,
                true,
                true,
                true,
                None,
                utc_now()
            )),
            vec![AlertKind::Approaching { percent: 75 }]
        );
        let mut exhausted = AlertMemory::new();
        assert_eq!(
            kinds(&run_default(
                &mut exhausted,
                &live_usage(vec![window(0.5, None, true)], utc_now()),
                None
            )),
            vec![AlertKind::Spent]
        );
        let mut almost = AlertMemory::new();
        assert_eq!(
            kinds(&run_default(
                &mut almost,
                &live_usage(vec![window(0.996, None, false)], utc_now()),
                None
            )),
            vec![AlertKind::Approaching { percent: 90 }]
        );
        let mut sequence = AlertMemory::new();
        assert_eq!(
            kinds(&run_default(
                &mut sequence,
                &live_usage(vec![window(0.91, None, false)], utc_now()),
                None
            )),
            vec![AlertKind::Approaching { percent: 90 }]
        );
        assert_eq!(
            kinds(&run_default(
                &mut sequence,
                &live_usage(vec![window(1., None, false)], utc_now()),
                None
            )),
            vec![AlertKind::Spent]
        );
        assert!(
            run_default(
                &mut sequence,
                &live_usage(vec![window(1., None, false)], utc_now()),
                None
            )
            .is_empty()
        );
    }

    // AlertMemoryTests reset timing and oscillation.
    #[test]
    fn reset_rules() {
        let first = Instant::from_timestamp(1_800_003_600, 0).unwrap();
        let mut memory = AlertMemory::new();
        let _ = run_default(
            &mut memory,
            &live_usage(vec![window(0.95, Some(first), false)], utc_now()),
            None,
        );
        let moved = run_default(
            &mut memory,
            &live_usage(
                vec![window(
                    0.,
                    Some(first + TimeDelta::seconds(7 * 86_400)),
                    false,
                )],
                utc_now(),
            ),
            None,
        );
        assert_eq!(kinds(&moved), vec![AlertKind::Reset]);
        let mut rolling = AlertMemory::new();
        let _ = run_default(
            &mut rolling,
            &live_usage(vec![window(0.95, None, false)], utc_now()),
            None,
        );
        assert!(
            run_default(
                &mut rolling,
                &live_usage(vec![window(0.89, None, false)], utc_now()),
                None
            )
            .is_empty()
        );
        let mut osc = AlertMemory::new();
        assert_eq!(
            run_default(
                &mut osc,
                &live_usage(vec![window(0.95, None, false)], utc_now()),
                None
            )
            .len(),
            1
        );
        assert!(
            run_default(
                &mut osc,
                &live_usage(vec![window(0.89, None, false)], utc_now()),
                None
            )
            .is_empty()
        );
        assert!(
            run_default(
                &mut osc,
                &live_usage(vec![window(0.93, None, false)], utc_now()),
                None
            )
            .is_empty()
        );
        assert!(
            run_default(
                &mut osc,
                &live_usage(vec![window(0.88, None, false)], utc_now()),
                None
            )
            .is_empty()
        );
        assert!(
            run_default(
                &mut osc,
                &live_usage(vec![window(0.97, None, false)], utc_now()),
                None
            )
            .is_empty()
        );
        let mut turnover = AlertMemory::new();
        let _ = run_default(
            &mut turnover,
            &live_usage(vec![window(0.95, None, false)], utc_now()),
            None,
        );
        let _ = run_default(
            &mut turnover,
            &live_usage(vec![window(0.89, None, false)], utc_now()),
            None,
        );
        assert_eq!(
            kinds(&run_default(
                &mut turnover,
                &live_usage(vec![window(0.05, None, false)], utc_now()),
                None
            )),
            vec![AlertKind::Reset]
        );
        assert_eq!(
            kinds(&run_default(
                &mut turnover,
                &live_usage(vec![window(0.94, None, false)], utc_now()),
                None
            )),
            vec![AlertKind::Approaching { percent: 90 }]
        );
        let mut quiet = AlertMemory::new();
        let _ = run_default(
            &mut quiet,
            &live_usage(vec![window(0.12, Some(first), false)], utc_now()),
            None,
        );
        assert!(
            run_default(
                &mut quiet,
                &live_usage(
                    vec![window(
                        0.,
                        Some(first + TimeDelta::seconds(7 * 86_400)),
                        false
                    )],
                    utc_now()
                ),
                None
            )
            .is_empty()
        );
        let mut switch_off = AlertMemory::new();
        let raw = live_usage(vec![window(0.95, None, false)], utc_now());
        let _ = run(
            &mut switch_off,
            &raw,
            State::Live,
            AlertThreshold::Ninety,
            false,
            true,
            true,
            None,
            utc_now(),
        );
        assert!(
            run(
                &mut switch_off,
                &live_usage(vec![window(0.10, None, false)], utc_now()),
                State::Live,
                AlertThreshold::Ninety,
                false,
                true,
                true,
                None,
                utc_now()
            )
            .is_empty()
        );
        assert_eq!(
            kinds(&run(
                &mut switch_off,
                &live_usage(vec![window(0.92, None, false)], utc_now()),
                State::Live,
                AlertThreshold::Ninety,
                false,
                true,
                true,
                None,
                utc_now()
            )),
            vec![AlertKind::Approaching { percent: 90 }]
        );
    }

    // AlertMemoryTests failure streak and standing rules.
    #[test]
    fn failure_and_standing_rules() {
        let mut memory = AlertMemory::new();
        let reason = State::Unavailable {
            reason: Unavailability::Unreachable,
        };
        assert!(
            run_default(&mut memory, &unavailable(Unavailability::Unreachable), None).is_empty()
        );
        assert!(
            run_default(&mut memory, &unavailable(Unavailability::Unreachable), None).is_empty()
        );
        let third = run_default(&mut memory, &unavailable(Unavailability::Unreachable), None);
        assert_eq!(
            kinds(&third),
            vec![AlertKind::Unreadable(Some(Unavailability::Unreachable))]
        );
        assert!(
            run_default(&mut memory, &unavailable(Unavailability::Unreachable), None).is_empty()
        );
        let mut cleared = AlertMemory::new();
        for _ in 0..3 {
            let _ = run_default(
                &mut cleared,
                &unavailable(Unavailability::Unreachable),
                None,
            );
        }
        let _ = run_default(
            &mut cleared,
            &live_usage(vec![window(0.1, None, false)], utc_now()),
            None,
        );
        assert!(
            run_default(
                &mut cleared,
                &unavailable(Unavailability::Unreachable),
                None
            )
            .is_empty()
        );
        assert!(
            run_default(
                &mut cleared,
                &unavailable(Unavailability::Unreachable),
                None
            )
            .is_empty()
        );
        assert_eq!(
            run_default(
                &mut cleared,
                &unavailable(Unavailability::Unreachable),
                None
            )
            .len(),
            1
        );
        for reason in [
            Unavailability::ApiKeyMissing,
            Unavailability::NotSignedIn,
            Unavailability::AntigravityNotRunning,
            Unavailability::GrokBotNotIncluded,
            Unavailability::NoLimitsReported,
            Unavailability::Loading,
            Unavailability::CodexNotInstalled,
            Unavailability::VolcengineSignInRequired,
        ] {
            let mut memory = AlertMemory::new();
            for _ in 0..5 {
                assert!(run_default(&mut memory, &unavailable(reason), None).is_empty());
            }
        }
        for reason in [
            Unavailability::ClaudeLoginExpired,
            Unavailability::CursorLoginExpired,
            Unavailability::CursorKeyRefused,
            Unavailability::GrokLoginExpired,
            Unavailability::SignedOut,
            Unavailability::ApiKeyRefused,
            Unavailability::ServerError,
        ] {
            let mut memory = AlertMemory::new();
            let _ = run_default(&mut memory, &unavailable(reason), None);
            let _ = run_default(&mut memory, &unavailable(reason), None);
            assert_eq!(
                run_default(&mut memory, &unavailable(reason), None).len(),
                1
            );
        }
        let mut offline = AlertMemory::new();
        for _ in 0..2 {
            let _ = run(
                &mut offline,
                &unavailable(Unavailability::Unreachable),
                reason,
                AlertThreshold::Off,
                true,
                true,
                true,
                None,
                utc_now(),
            );
        }
        assert_eq!(
            run(
                &mut offline,
                &unavailable(Unavailability::Unreachable),
                reason,
                AlertThreshold::Off,
                true,
                true,
                true,
                None,
                utc_now()
            )
            .len(),
            1
        );
        let mut no_failure = AlertMemory::new();
        for _ in 0..5 {
            assert!(
                run(
                    &mut no_failure,
                    &unavailable(Unavailability::Unreachable),
                    reason,
                    AlertThreshold::Ninety,
                    true,
                    false,
                    true,
                    None,
                    utc_now()
                )
                .is_empty()
            );
        }
        let mut fresh_stale = AlertMemory::new();
        let recent = utc_now() - TimeDelta::seconds(120);
        for _ in 0..5 {
            let mut stale = live_usage(vec![window(0.5, None, false)], recent);
            stale.state = State::Stale;
            assert!(run_default(&mut fresh_stale, &stale, None).is_empty());
        }
        let mut push = AlertMemory::new();
        let ancient = utc_now() - TimeDelta::seconds(6 * 3600);
        for _ in 0..6 {
            let mut stale = live_usage(vec![window(0.5, None, false)], ancient);
            stale.state = State::Stale;
            assert!(
                run(
                    &mut push,
                    &stale,
                    State::Stale,
                    AlertThreshold::Ninety,
                    true,
                    true,
                    false,
                    None,
                    utc_now()
                )
                .is_empty()
            );
        }
        let mut answered = AlertMemory::new();
        for _ in 0..3 {
            let _ = run_default(
                &mut answered,
                &unavailable(Unavailability::Unreachable),
                None,
            );
        }
        let _ = run_default(
            &mut answered,
            &unavailable(Unavailability::NoLimitsReported),
            None,
        );
        let mut produced = Vec::new();
        for _ in 0..3 {
            produced.extend(run_default(
                &mut answered,
                &unavailable(Unavailability::Unreachable),
                None,
            ));
        }
        assert_eq!(produced.len(), 1);
        for reason in [
            Unavailability::AntigravityNotAnswering,
            Unavailability::AntigravityNotRunning,
        ] {
            let mut memory = AlertMemory::new();
            for _ in 0..5 {
                assert!(run_default(&mut memory, &unavailable(reason), None).is_empty());
            }
        }
        let mut aged = AlertMemory::new();
        let old = utc_now() - TimeDelta::seconds(3600);
        for _ in 0..2 {
            let mut stale = live_usage(vec![window(0.5, None, false)], old);
            stale.state = State::Stale;
            let _ = run_default(&mut aged, &stale, None);
        }
        let mut stale = live_usage(vec![window(0.5, None, false)], old);
        stale.state = State::Stale;
        assert_eq!(
            kinds(&run_default(&mut aged, &stale, None)),
            vec![AlertKind::Unreadable(None)]
        );
        let mut no_windows = AlertMemory::new();
        let _ = run_default(
            &mut no_windows,
            &live_usage(vec![window(0.95, None, false)], utc_now()),
            None,
        );
        let mut cached = live_usage(
            vec![window(0.10, None, false)],
            utc_now() - TimeDelta::seconds(60),
        );
        cached.state = State::Stale;
        assert!(run_default(&mut no_windows, &cached, None).is_empty());
        let mut independent = AlertMemory::new();
        let mut weekly_window = window(0.95, None, false);
        weekly_window.id = "weekly".into();
        let mut five = window(0.20, None, false);
        five.id = "5h".into();
        let alerts = run_default(
            &mut independent,
            &live_usage(vec![weekly_window, five], utc_now()),
            None,
        );
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].window.as_ref().unwrap().id, "weekly");
        let _ = reason;
    }

    // ResetReminderTests.creditReadGate / usage source route tests.
    #[test]
    fn route_rules() {
        let claude = AccountKey::primary(ProviderId::ClaudeCode);
        assert!(reports_only_when_used(UsageSource::Tooling, &claude));
        assert!(reports_only_when_used(UsageSource::Automatic, &claude));
        assert!(!reports_only_when_used(UsageSource::Endpoint, &claude));
        assert!(!reports_only_when_used(UsageSource::DesktopApp, &claude));
        let work = AccountKey {
            provider: ProviderId::ClaudeCode,
            slot: "work".into(),
        };
        assert!(!reports_only_when_used(UsageSource::Automatic, &work));
        for provider in ProviderId::ALL {
            if *provider != ProviderId::ClaudeCode {
                assert!(!reports_only_when_used(
                    UsageSource::Automatic,
                    &AccountKey::primary(*provider)
                ));
            }
        }
        let account = AccountKey::primary(ProviderId::Devin);
        let mut app_cache =
            ProviderUsage::unavailable(account.clone(), Unavailability::NoLimitsReported);
        app_cache.origin = Some(UsageRoute::AppCache);
        assert!(!stale_means_failure(
            UsageSource::Tooling,
            &app_cache,
            &account
        ));
        assert!(!stale_means_failure(
            UsageSource::Automatic,
            &app_cache,
            &account
        ));
        let mut endpoint_failure =
            ProviderUsage::unavailable(account.clone(), Unavailability::Unreachable);
        endpoint_failure.origin = Some(UsageRoute::Endpoint);
        assert!(stale_means_failure(
            UsageSource::Automatic,
            &endpoint_failure,
            &account
        ));
    }

    // AlertAccountInvalidationTests + coordinator trigger count.
    #[test]
    fn coordinator_says_once_and_forgets_an_account() {
        let now = utc_now();
        let account = AccountKey::primary(ProviderId::ClaudeCode);
        let env = offline("/home/user".into(), now);
        let mut alerts = UsageAlerts::new();
        let reading = live_usage(vec![window(0.95, None, false)], now);
        let settings = AlertSettings {
            threshold: AlertThreshold::Ninety,
            announces_reset: true,
            announces_failure: true,
            shown_accounts: [account.id()].into_iter().collect(),
            ..AlertSettings::default()
        };
        let silent = alerts.observe(
            env.storage.as_ref(),
            &reading,
            &reading,
            &account,
            UsageSource::Endpoint,
            &AlertSettings::default(),
            now,
        );
        assert!(silent.is_empty());
        assert!(env.storage.load(ALERTS_FILE).is_none());
        let produced = alerts.observe(
            env.storage.as_ref(),
            &reading,
            &reading,
            &account,
            UsageSource::Endpoint,
            &settings,
            now,
        );
        assert_eq!(produced.len(), 1);
        assert!(UsageAlerts::load(env.storage.as_ref()).memory == alerts.memory);
        let mut other = AccountKey::primary(ProviderId::Codex);
        other.slot = "work".into();
        alerts
            .memory
            .accounts
            .insert(other.id(), AlertAccount::default());
        alerts.reminders.said.insert(
            "credit|codex|a".into(),
            crate::reset_reminders::Said {
                at: now,
                stages: vec![],
            },
        );
        alerts.forget(&account, env.storage.as_ref());
        assert!(!alerts.memory.accounts.contains_key(&account.id()));
        assert!(alerts.memory.accounts.contains_key(&other.id()));
        assert!(!alerts.reminders.said.contains_key("credit|claudeCode|a"));
        assert_eq!(alerts.reminders.said.len(), 1);
        assert!(!alerts.weekly_readings.contains_key(&account.id()));
    }

    // ResetReminderTests credit reminders through coordinator.
    #[test]
    fn coordinator_reminder_trigger_count() {
        let now = utc_now();
        let account = AccountKey::primary(ProviderId::Codex);
        let env = offline("/home/user".into(), now);
        let settings = AlertSettings {
            alerts_before_credit_expiry: true,
            shown_accounts: [account.id()].into_iter().collect(),
            ..AlertSettings::default()
        };
        let mut alerts = UsageAlerts::new();
        let credit = ResetCredit {
            id: "a".into(),
            expires_at: now + TimeDelta::seconds(86_400 - 60),
        };
        alerts.observe_reset_credits(Some(&[credit]), &account, now, &settings);
        let storage = env.storage.as_ref();
        assert_eq!(alerts.consider_reminders(storage, &settings, now).len(), 1);
        let later = now + TimeDelta::seconds(60);
        assert!(
            alerts
                .consider_reminders(storage, &settings, later)
                .is_empty()
        );
        alerts.observe_reset_credits(Some(&[]), &account, later, &settings);
        assert!(
            alerts
                .consider_reminders(storage, &settings, later)
                .is_empty()
        );
    }
}

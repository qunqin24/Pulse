//! Notices a limit being spent where this computer's records cannot see it, so
//! the value estimate can stand down instead of dividing part of the spending
//! by the whole of the percentage. Mirrors Swift's `ElsewhereWatch`, including
//! the file it keeps.
//!
//! The evidence is a rise with nothing behind it: between two live readings of
//! one window in one cycle the percentage climbed at least `MINIMUM_RISE` while
//! the records show next to nothing spent. The cycle then stays marked until
//! the window resets.
use crate::{Instant, swift_date};
use chrono::TimeDelta;
use pulse_model::{AccountKey, ProviderId, ProviderUsage, State, UsageWindow};
use pulse_platform::Storage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FILE: &str = "used-elsewhere.json";
pub const MINIMUM_RISE: f64 = 0.02;
/// Less than this spent locally while the percentage rose two points is nothing.
pub const QUIET_SPEND: f64 = 0.05;
/// Fewer tokens than this in the span is no work at all.
pub const QUIET_TOKENS: f64 = 1_000.;
/// A request's percentage can land a reading late.
pub const LAG: i64 = 15 * 60;
/// Resets drift by a fraction of a second between readings.
const SAME_CYCLE: i64 = 120;

/// The providers whose spending is read from this computer's transcripts.
pub fn keeps_local_transcripts(provider: ProviderId) -> bool {
    matches!(provider, ProviderId::ClaudeCode | ProviderId::Codex)
}

/// Tokens as well as money: a model with no published price costs nothing in
/// dollars however hard it works.
pub fn spent_elsewhere(rise: f64, local_cost: f64, local_tokens: f64) -> bool {
    rise >= MINIMUM_RISE - 1e-9 && local_cost < QUIET_SPEND && local_tokens < QUIET_TOKENS
}

/// What has to be looked up in the records: what was spent from `from` to `to`.
pub struct Question {
    pub provider: ProviderId,
    pub from: Instant,
    pub to: Instant,
    account: String,
    key: String,
    resets: Instant,
    rise: f64,
    revision: u64,
}

#[derive(Clone, Copy)]
struct Point {
    fraction: f64,
    at: Instant,
    resets: Instant,
}

/// Written as Swift writes a `Date`.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Reset(#[serde(with = "swift_date")] Instant);

#[derive(Default)]
pub struct ElsewhereWatch {
    /// The cycle each window was seen spent elsewhere in, by its reset.
    cycles: BTreeMap<String, Reset>,
    last: BTreeMap<String, Point>,
    revisions: BTreeMap<String, u64>,
}

fn key(account: &str, window: &str) -> String {
    format!("{account}|{window}")
}

fn same_cycle(a: Instant, b: Instant) -> bool {
    (a - b).num_milliseconds().abs() < SAME_CYCLE * 1000
}

impl ElsewhereWatch {
    pub fn load(storage: &dyn Storage, now: Instant) -> Self {
        let mut cycles: BTreeMap<String, Reset> = storage
            .load(FILE)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        cycles.retain(|_, reset| reset.0 > now);
        Self {
            cycles,
            ..Self::default()
        }
    }

    /// Takes a live reading in: only account-wide windows, which are the ones
    /// the estimate is made for.
    pub fn observe(&mut self, reading: &ProviderUsage, now: Instant) -> Vec<Question> {
        let provider = reading.account.provider;
        let Some(observed) = reading.observed_at else {
            return Vec::new();
        };
        if !keeps_local_transcripts(provider) || reading.state != State::Live {
            return Vec::new();
        }
        let account = reading.account.id();
        let mut questions = Vec::new();
        for window in reading.windows.iter().filter(|w| w.scope.is_none()) {
            let Some(resets) = window.resets_at.filter(|at| *at > now) else {
                continue;
            };
            let key = key(&account, &window.id);
            let point = Point {
                fraction: window.used_fraction,
                at: observed,
                resets,
            };
            let Some(previous) = self.last.insert(key.clone(), point) else {
                continue;
            };
            let rise = point.fraction - previous.fraction;
            if !same_cycle(previous.resets, resets)
                || observed <= previous.at
                || rise < MINIMUM_RISE - 1e-9
                || self.is_marked(&key, resets)
            {
                continue;
            }
            questions.push(Question {
                provider,
                from: previous.at - TimeDelta::seconds(LAG),
                to: observed,
                revision: self.revisions.get(&account).copied().unwrap_or(0),
                account: account.clone(),
                key,
                resets,
                rise,
            });
        }
        questions
    }

    /// What the records held for a question's span.
    pub fn answer(
        &mut self,
        question: Question,
        local_cost: f64,
        local_tokens: f64,
        storage: &dyn Storage,
        now: Instant,
    ) {
        let current = self.revisions.get(&question.account).copied().unwrap_or(0);
        if question.revision != current || !spent_elsewhere(question.rise, local_cost, local_tokens)
        {
            return;
        }
        self.cycles.retain(|_, reset| reset.0 > now);
        self.cycles.insert(question.key, Reset(question.resets));
        self.save(storage);
    }

    /// Whether this window's current cycle has been seen spent elsewhere.
    pub fn used_elsewhere(&self, window: &UsageWindow, account: &AccountKey) -> bool {
        window
            .resets_at
            .is_some_and(|resets| self.is_marked(&key(&account.id(), &window.id), resets))
    }

    fn is_marked(&self, key: &str, resets: Instant) -> bool {
        self.cycles
            .get(key)
            .is_some_and(|reset| same_cycle(reset.0, resets))
    }

    pub fn forget(&mut self, account: &AccountKey, storage: &dyn Storage) {
        if !keeps_local_transcripts(account.provider) {
            return;
        }
        let id = account.id();
        *self.revisions.entry(id.clone()).or_insert(0) += 1;
        let prefix = key(&id, "");
        self.last.retain(|key, _| !key.starts_with(&prefix));
        let held = self.cycles.len();
        self.cycles.retain(|key, _| !key.starts_with(&prefix));
        if self.cycles.len() != held {
            self.save(storage);
        }
    }

    fn save(&self, storage: &dyn Storage) {
        if let Ok(bytes) = serde_json::to_vec(&self.cycles) {
            storage.save(FILE, Some(bytes));
        }
    }
}

/// Swift's `ElsewhereWatchTests`, and the file.
#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::Kind;
    use pulse_platform::replay::MemoryStorage;

    fn now() -> Instant {
        Instant::from_timestamp(1_800_000_000, 0).unwrap()
    }

    fn after(seconds: i64) -> Instant {
        now() + TimeDelta::seconds(seconds)
    }

    fn claude() -> AccountKey {
        AccountKey::primary(ProviderId::ClaudeCode)
    }

    fn reading(account: &AccountKey, used: f64, at: i64, resets: i64) -> ProviderUsage {
        let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(after(at)));
        usage.windows = vec![UsageWindow::new(
            "claudeCode.session.all",
            Kind::FiveHour,
            used,
            5 * 3600,
            Some(after(resets)),
        )];
        usage
    }

    const RESETS: i64 = 3 * 3600;

    /// Two readings five minutes apart, and what was spent between them.
    fn observe(
        watch: &mut ElsewhereWatch,
        storage: &MemoryStorage,
        account: &AccountKey,
        to: f64,
        cost: f64,
        tokens: f64,
    ) {
        assert!(
            watch
                .observe(&reading(account, 0.10, -600, RESETS), now())
                .is_empty()
        );
        for question in watch.observe(&reading(account, to, -300, RESETS), now()) {
            assert_eq!(question.from, after(-600 - LAG));
            assert_eq!(question.to, after(-300));
            watch.answer(question, cost, tokens, storage, now());
        }
    }

    fn marked(watch: &ElsewhereWatch, account: &AccountKey, resets: i64) -> bool {
        watch.used_elsewhere(&reading(account, 0.12, 0, resets).windows[0], account)
    }

    #[test]
    fn two_points_gone_with_nothing_spent_here_marks_the_cycle() {
        let storage = MemoryStorage::default();
        let mut watch = ElsewhereWatch::default();
        observe(&mut watch, &storage, &claude(), 0.12, 0., 0.);
        assert!(marked(&watch, &claude(), RESETS));
        // The next cycle starts clean.
        assert!(!marked(&watch, &claude(), RESETS + 5 * 3600));
    }

    #[test]
    fn changing_the_login_drops_marks_and_pending_comparisons_for_that_slot_only() {
        let storage = MemoryStorage::default();
        let mut watch = ElsewhereWatch::default();
        let extra = AccountKey {
            provider: ProviderId::ClaudeCode,
            slot: "other".into(),
        };
        let mut pending = Vec::new();
        for account in [claude(), extra.clone()] {
            watch.observe(&reading(&account, 0.1, -600, RESETS), now());
            pending.extend(watch.observe(&reading(&account, 0.2, 0, RESETS), now()));
        }
        watch.forget(&claude(), &storage);
        for question in pending {
            watch.answer(question, 0., 0., &storage, now());
        }
        assert!(!marked(&watch, &claude(), RESETS));
        assert!(marked(&watch, &extra, RESETS));
        watch.forget(&extra, &storage);
        assert!(!marked(&watch, &extra, RESETS));
    }

    #[test]
    fn a_rise_this_computer_paid_for_or_a_one_point_tick_marks_nothing() {
        let storage = MemoryStorage::default();
        for (to, cost) in [(0.13, 3.), (0.11, 0.)] {
            let mut watch = ElsewhereWatch::default();
            observe(&mut watch, &storage, &claude(), to, cost, 0.);
            assert!(!marked(&watch, &claude(), RESETS));
        }
    }

    #[test]
    fn the_rule_itself() {
        assert!(spent_elsewhere(0.02, 0., 0.));
        assert!(!spent_elsewhere(0.01, 0., 0.));
        assert!(!spent_elsewhere(0.05, 1., 0.));
        // Work here on a model with no price, or before prices were fetched.
        assert!(!spent_elsewhere(0.05, 0., 40_000.));
    }

    #[test]
    fn only_tools_with_transcripts_and_live_readings_are_asked_about() {
        let mut watch = ElsewhereWatch::default();
        let kimi = AccountKey::primary(ProviderId::KimiCode);
        watch.observe(&reading(&kimi, 0.1, -600, RESETS), now());
        assert!(
            watch
                .observe(&reading(&kimi, 0.5, 0, RESETS), now())
                .is_empty()
        );
        let mut stale = reading(&claude(), 0.5, 0, RESETS);
        stale.state = State::Stale;
        watch.observe(&reading(&claude(), 0.1, -600, RESETS), now());
        assert!(watch.observe(&stale, now()).is_empty());
    }

    #[test]
    fn a_mark_outlasts_a_launch_in_swift_s_format() {
        let storage = MemoryStorage::default();
        let mut watch = ElsewhereWatch::default();
        observe(&mut watch, &storage, &claude(), 0.12, 0., 0.);
        let saved: serde_json::Value =
            serde_json::from_slice(&storage.load(FILE).unwrap()).unwrap();
        // Seconds since 2001, as `JSONEncoder` writes a `Date`.
        assert_eq!(
            saved["claudeCode|claudeCode.session.all"].as_f64(),
            Some((1_800_000_000 + RESETS - 978_307_200) as f64)
        );
        assert!(marked(
            &ElsewhereWatch::load(&storage, now()),
            &claude(),
            RESETS
        ));
        let later = ElsewhereWatch::load(&storage, after(RESETS + 1));
        assert!(!marked(&later, &claude(), RESETS));
    }
}

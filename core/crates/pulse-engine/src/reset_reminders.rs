//! Reminders before a weekly reset or a reset credit expires.
use crate::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageWindow,
};
use chrono::TimeDelta;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const STAGES: [i64; 2] = [86_400, 3_600];
pub const SAME_DEADLINE_SECONDS: i64 = 3_600;

#[allow(clippy::large_enum_variant)]
#[derive(Clone, PartialEq)]
pub enum ResetSubject {
    WeeklyReset(UsageWindow),
    CreditExpiry { id: String },
}

#[derive(Clone, PartialEq)]
pub struct ResetDeadline {
    pub account: AccountKey,
    pub subject: ResetSubject,
    pub at: Instant,
}

impl ResetDeadline {
    pub fn key(&self) -> String {
        match &self.subject {
            ResetSubject::WeeklyReset(window) => {
                format!("weekly|{}|{}", self.account.id(), window.id)
            }
            ResetSubject::CreditExpiry { id } => {
                format!("credit|{}|{}", self.account.id(), id)
            }
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct ResetReminder {
    pub deadline: ResetDeadline,
    pub stage: i64,
}

pub use pulse_providers::codex_account::CodexResetCredit as ResetCredit;

impl std::fmt::Debug for ResetDeadline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ResetDeadline({}, {})", self.key(), self.at)
    }
}

impl std::fmt::Debug for ResetReminder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ResetReminder({}, {})", self.deadline.key(), self.stage)
    }
}

impl std::fmt::Debug for HeldResetCredits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeldResetCredits")
            .field("answers", &self.answers.len())
            .field("on_since", &self.on_since)
            .field("is_on", &self.is_on)
            .finish()
    }
}

pub struct ResetReminderRule;

impl ResetReminderRule {
    pub fn weekly_providers() -> [ProviderId; 1] {
        [ProviderId::Codex]
    }

    pub fn is_weekly_provider(provider: ProviderId) -> bool {
        provider == ProviderId::Codex
    }

    pub fn weekly_deadline(reading: &ProviderUsage, now: Instant) -> Option<ResetDeadline> {
        if !Self::is_weekly_provider(reading.account.provider)
            || reading.state != State::Live
            || reading.observed_at.is_none()
        {
            return None;
        }
        let current = reading.current(now)?;
        let window = current
            .windows
            .iter()
            .find(|w| w.kind == Kind::Weekly && w.scope.is_none())?;
        let resets_at = window.resets_at?;
        if resets_at <= now || window.is_spent() {
            return None;
        }
        Some(ResetDeadline {
            account: reading.account.clone(),
            subject: ResetSubject::WeeklyReset(window.clone()),
            at: resets_at,
        })
    }

    pub fn held_weekly(
        held: Option<ProviderUsage>,
        after: &ProviderUsage,
        raw: &ProviderUsage,
    ) -> Option<ProviderUsage> {
        match (&raw.state, &after.state) {
            (State::Live, State::Live) => Some(after.clone()),
            (State::Unavailable { reason }, _) if Self::drops_held_weekly(*reason) => None,
            _ => held,
        }
    }

    pub fn drops_held_weekly(reason: Unavailability) -> bool {
        matches!(
            reason,
            Unavailability::SignInRequired
                | Unavailability::SignedOut
                | Unavailability::NotSignedIn
                | Unavailability::NoLimitsReported
                | Unavailability::NoPlan
        )
    }

    pub fn credit_deadlines(
        credits: &[ResetCredit],
        account: &AccountKey,
        read_at: Instant,
        now: Instant,
    ) -> Vec<ResetDeadline> {
        if now - read_at > TimeDelta::hours(24) {
            return vec![];
        }
        credits
            .iter()
            .filter(|credit| credit.expires_at > now)
            .map(|credit| ResetDeadline {
                account: account.clone(),
                subject: ResetSubject::CreditExpiry {
                    id: credit.id.clone(),
                },
                at: credit.expires_at,
            })
            .collect()
    }
}

#[derive(Clone)]
struct HeldAnswer {
    account: AccountKey,
    credits: Vec<ResetCredit>,
    read_at: Instant,
}

#[derive(Clone, Default)]
pub struct HeldResetCredits {
    answers: BTreeMap<String, HeldAnswer>,
    on_since: Option<Instant>,
    is_on: bool,
}

impl HeldResetCredits {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.answers.is_empty()
    }

    pub fn on_since(&self) -> Option<Instant> {
        self.on_since
    }

    pub fn record(&mut self, credits: Option<&[ResetCredit]>, account: &AccountKey, at: Instant) {
        if let Some(credits) = credits {
            self.answers.insert(
                account.id(),
                HeldAnswer {
                    account: account.clone(),
                    credits: credits.to_vec(),
                    read_at: at,
                },
            );
        }
    }

    pub fn forget(&mut self, account: &AccountKey) {
        self.answers.remove(&account.id());
    }

    pub fn reminder(&mut self, is_on: bool, at: Instant) {
        if is_on && !self.is_on {
            self.on_since = Some(at);
        }
        if !is_on {
            self.on_since = None;
        }
        self.is_on = is_on;
    }

    pub fn deadlines(&self, shown: &BTreeSet<String>, now: Instant) -> Vec<ResetDeadline> {
        let Some(on_since) = self.on_since else {
            return vec![];
        };
        let mut result = Vec::new();
        for (id, held) in &self.answers {
            if !shown.contains(id) || held.read_at < on_since {
                continue;
            }
            result.extend(ResetReminderRule::credit_deadlines(
                &held.credits,
                &held.account,
                held.read_at,
                now,
            ));
        }
        result
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Said {
    #[serde(with = "crate::swift_date")]
    pub at: Instant,
    pub stages: Vec<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResetReminderMemory {
    #[serde(default)]
    pub said: BTreeMap<String, Said>,
}

impl ResetReminderMemory {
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
        let weekly = format!("weekly|{}|", account.id());
        let credit = format!("credit|{}|", account.id());
        self.said
            .retain(|key, _| !key.starts_with(&weekly) && !key.starts_with(&credit));
    }

    pub fn reminders(&mut self, deadlines: &[ResetDeadline], now: Instant) -> Vec<ResetReminder> {
        let items: Vec<(String, Instant)> = deadlines.iter().map(|d| (d.key(), d.at)).collect();
        self.due(&items, now)
            .into_iter()
            .filter_map(|(index, stage)| {
                Some(ResetReminder {
                    deadline: deadlines.get(index)?.clone(),
                    stage,
                })
            })
            .collect()
    }

    /// `reminders` over deadlines known only by their key and time: which of
    /// them are due, by position, and at what stage.
    pub fn due(&mut self, deadlines: &[(String, Instant)], now: Instant) -> Vec<(usize, i64)> {
        self.said.retain(|_, said| said.at > now);
        let mut due = Vec::new();
        for (index, (key, at)) in deadlines.iter().enumerate() {
            let at = *at;
            if at <= now {
                continue;
            }
            let mut record = match self.said.get(key) {
                Some(known) if seconds((known.at - at).abs()) <= SAME_DEADLINE_SECONDS as f64 => {
                    Said {
                        at,
                        stages: known.stages.clone(),
                    }
                }
                _ => Said {
                    at,
                    stages: Vec::new(),
                },
            };
            let left = seconds(at - now);
            if let Some(stage) = STAGES
                .iter()
                .copied()
                .filter(|stage| left <= *stage as f64)
                .min()
            {
                if !record.stages.contains(&stage) {
                    due.push((index, stage));
                    let mut stages: BTreeSet<i64> = record.stages.iter().copied().collect();
                    stages.extend(STAGES.iter().copied().filter(|s| *s >= stage));
                    record.stages = stages.into_iter().rev().collect();
                }
            }
            self.said.insert(key.clone(), record);
        }
        due
    }

    pub fn next_check(&self, deadlines: &[ResetDeadline], now: Instant) -> Option<Instant> {
        let items: Vec<(String, Instant)> = deadlines.iter().map(|d| (d.key(), d.at)).collect();
        self.next(&items, now)
    }

    pub fn next(&self, deadlines: &[(String, Instant)], now: Instant) -> Option<Instant> {
        let mut earliest: Option<Instant> = None;
        for (key, deadline) in deadlines {
            let deadline = *deadline;
            let record = self.said.get(key).filter(|known| {
                seconds((known.at - deadline).abs()) <= SAME_DEADLINE_SECONDS as f64
            });
            for stage in STAGES {
                if record.is_some_and(|known| known.stages.contains(&stage)) {
                    continue;
                }
                let at = deadline - TimeDelta::seconds(stage);
                if at > now && earliest.is_none_or(|current| at < current) {
                    earliest = Some(at);
                }
            }
        }
        earliest
    }
}

fn seconds(d: TimeDelta) -> f64 {
    d.as_seconds_f64()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::cloned_ref_to_slice_refs)]
    use super::*;
    use crate::{ProviderUsage, Unavailability, UsageWindow};
    use chrono::TimeDelta;

    fn now() -> Instant {
        Instant::from_timestamp(1_800_000_000, 0).unwrap()
    }
    const HOUR: i64 = 3_600;
    const DAY: i64 = 86_400;

    fn weekly(
        used: f64,
        resets_at: Option<Instant>,
        exhausted: bool,
        scope: Option<&str>,
        id: &str,
    ) -> UsageWindow {
        UsageWindow {
            scope: scope.map(str::to_owned),
            is_exhausted: exhausted,
            resets_at,
            ..UsageWindow::new(id, Kind::Weekly, used, 604_800, None)
        }
    }

    fn reading(
        windows: Vec<UsageWindow>,
        account: AccountKey,
        state: State,
        observed_at: Option<Instant>,
    ) -> ProviderUsage {
        let mut usage = ProviderUsage::new(account, state, observed_at);
        usage.windows = windows;
        usage
    }

    fn codex() -> AccountKey {
        AccountKey::primary(ProviderId::Codex)
    }

    fn deadline(at: Instant) -> ResetDeadline {
        ResetDeadline {
            account: codex(),
            subject: ResetSubject::WeeklyReset(weekly(
                0.65,
                Some(at),
                false,
                None,
                "codex.secondary_window",
            )),
            at,
        }
    }

    // ResetReminderTests.liveWeeklyIsADeadline
    #[test]
    fn live_weekly_is_a_deadline() {
        let resets = now() + TimeDelta::seconds(5 * HOUR);
        let found = ResetReminderRule::weekly_deadline(
            &reading(
                vec![weekly(
                    0.65,
                    Some(resets),
                    false,
                    None,
                    "codex.secondary_window",
                )],
                codex(),
                State::Live,
                Some(now()),
            ),
            now(),
        )
        .unwrap();
        assert_eq!(found.at, resets);
        assert!(found.account == codex());
        let work = AccountKey {
            provider: ProviderId::Codex,
            slot: "work".into(),
        };
        let other = ResetReminderRule::weekly_deadline(
            &reading(
                vec![weekly(
                    0.65,
                    Some(resets),
                    false,
                    None,
                    "codex.secondary_window",
                )],
                work.clone(),
                State::Live,
                Some(now()),
            ),
            now(),
        )
        .unwrap();
        assert!(other.account == work);
        assert_ne!(other.key(), found.key());
    }

    // ResetReminderTests.nothingToSay
    #[test]
    fn nothing_to_say() {
        let soon = now() + TimeDelta::seconds(HOUR / 2);
        let cases = vec![
            reading(
                vec![weekly(0.65, Some(soon), true, None, "w")],
                codex(),
                State::Live,
                Some(now()),
            ),
            reading(
                vec![weekly(1., Some(soon), false, None, "w")],
                codex(),
                State::Live,
                Some(now()),
            ),
            reading(
                vec![weekly(0.65, None, false, None, "w")],
                codex(),
                State::Live,
                Some(now()),
            ),
            reading(
                vec![weekly(
                    0.65,
                    Some(now() - TimeDelta::seconds(60)),
                    false,
                    None,
                    "w",
                )],
                codex(),
                State::Live,
                Some(now()),
            ),
            reading(
                vec![weekly(
                    0.65,
                    Some(soon),
                    false,
                    Some("GPT-5.3-Codex-Spark"),
                    "w",
                )],
                codex(),
                State::Live,
                Some(now()),
            ),
            reading(
                vec![weekly(0.65, Some(soon), false, None, "w")],
                AccountKey::primary(ProviderId::ClaudeCode),
                State::Live,
                Some(now()),
            ),
        ];
        for reading in cases {
            assert_eq!(ResetReminderRule::weekly_deadline(&reading, now()), None);
        }
    }

    // ResetReminderTests.onlyLiveReadings
    #[test]
    fn only_live_readings() {
        let resets = now() + TimeDelta::seconds(HOUR / 2);
        let w = weekly(0.65, Some(resets), false, None, "w");
        assert_eq!(
            ResetReminderRule::weekly_deadline(
                &reading(vec![w.clone()], codex(), State::Stale, Some(now())),
                now()
            ),
            None
        );
        assert_eq!(
            ResetReminderRule::weekly_deadline(
                &reading(vec![w.clone()], codex(), State::Live, None),
                now()
            ),
            None
        );
        let old = now() - TimeDelta::seconds(24 * HOUR + 1);
        assert_eq!(
            ResetReminderRule::weekly_deadline(
                &reading(vec![w.clone()], codex(), State::Live, Some(old)),
                now()
            ),
            None
        );
        let recent = now() - TimeDelta::seconds(24 * HOUR - 60);
        assert!(
            ResetReminderRule::weekly_deadline(
                &reading(vec![w], codex(), State::Live, Some(recent)),
                now()
            )
            .is_some()
        );
    }

    // ResetReminderTests.heldWeeklyReading
    #[test]
    fn held_weekly_reading() {
        let resets = now() + TimeDelta::seconds(5 * HOUR);
        let held = reading(
            vec![weekly(0.65, Some(resets), false, None, "w")],
            codex(),
            State::Live,
            Some(now()),
        );
        let cached = reading(
            vec![weekly(0.65, Some(resets), false, None, "w")],
            codex(),
            State::Stale,
            Some(now()),
        );
        let keeps = [
            Unavailability::SystemProxyOff,
            Unavailability::Loading,
            Unavailability::AwaitingResponse,
            Unavailability::CodexNotInstalled,
            Unavailability::Unreachable,
            Unavailability::ServerError,
            Unavailability::RateLimited,
            Unavailability::CodexServerFailed,
            Unavailability::UnreadableReply,
        ];
        for reason in keeps {
            let raw = ProviderUsage::unavailable(codex(), reason);
            let kept = ResetReminderRule::held_weekly(Some(held.clone()), &cached, &raw);
            assert!(kept == Some(held.clone()));
            assert_eq!(
                ResetReminderRule::weekly_deadline(&kept.unwrap(), now())
                    .unwrap()
                    .at,
                resets
            );
        }
        let drops = [
            Unavailability::SignInRequired,
            Unavailability::SignedOut,
            Unavailability::NotSignedIn,
            Unavailability::NoLimitsReported,
            Unavailability::NoPlan,
        ];
        for reason in drops {
            let raw = ProviderUsage::unavailable(codex(), reason);
            assert!(ResetReminderRule::held_weekly(Some(held.clone()), &raw, &raw).is_none());
        }
        let newer = reading(
            vec![weekly(0.8, Some(resets), false, None, "w")],
            codex(),
            State::Live,
            Some(now()),
        );
        assert!(ResetReminderRule::held_weekly(Some(held), &newer, &newer) == Some(newer));
    }

    // ResetReminderTests.stagesOnceEach
    #[test]
    fn stages_once_each() {
        let resets = now() + TimeDelta::seconds(3 * DAY);
        let deadline = deadline(resets);
        let mut memory = ResetReminderMemory::new();
        let mut clock = resets - TimeDelta::seconds(25 * HOUR);
        assert!(memory.reminders(&[deadline.clone()], clock).is_empty());
        assert_eq!(
            memory.next_check(&[deadline.clone()], clock),
            Some(resets - TimeDelta::seconds(DAY))
        );
        clock = resets - TimeDelta::seconds(DAY) + TimeDelta::seconds(1);
        assert_eq!(
            memory
                .reminders(&[deadline.clone()], clock)
                .iter()
                .map(|r| r.stage)
                .collect::<Vec<_>>(),
            vec![DAY]
        );
        assert!(
            memory
                .reminders(&[deadline.clone()], clock + TimeDelta::seconds(600))
                .is_empty()
        );
        assert_eq!(
            memory.next_check(&[deadline.clone()], clock),
            Some(resets - TimeDelta::seconds(HOUR))
        );
        clock = resets - TimeDelta::seconds(HOUR) + TimeDelta::seconds(1);
        assert_eq!(
            memory
                .reminders(&[deadline.clone()], clock)
                .iter()
                .map(|r| r.stage)
                .collect::<Vec<_>>(),
            vec![HOUR]
        );
        assert!(
            memory
                .reminders(&[deadline.clone()], clock + TimeDelta::seconds(60))
                .is_empty()
        );
        assert_eq!(memory.next_check(&[deadline], clock), None);
    }

    // ResetReminderTests.lateFirstSighting
    #[test]
    fn late_first_sighting() {
        let resets = now() + TimeDelta::seconds(30 * 60);
        let deadline = deadline(resets);
        let mut memory = ResetReminderMemory::new();
        assert_eq!(
            memory
                .reminders(&[deadline.clone()], now())
                .iter()
                .map(|r| r.stage)
                .collect::<Vec<_>>(),
            vec![HOUR]
        );
        assert!(
            memory
                .reminders(&[deadline.clone()], now() + TimeDelta::seconds(60))
                .is_empty()
        );
        assert_eq!(memory.next_check(&[deadline], now()), None);
    }

    // ResetReminderTests.pastDeadline
    #[test]
    fn past_deadline() {
        let resets = now() + TimeDelta::seconds(HOUR / 2);
        let mut memory = ResetReminderMemory::new();
        let _ = memory.reminders(&[deadline(resets)], now());
        assert!(!memory.said.is_empty());
        let after = resets + TimeDelta::seconds(1);
        assert!(memory.reminders(&[deadline(resets)], after).is_empty());
        assert!(memory.said.is_empty());
    }

    // ResetReminderTests.newCycle
    #[test]
    fn new_cycle() {
        let resets = now() + TimeDelta::seconds(HOUR / 2);
        let mut memory = ResetReminderMemory::new();
        assert_eq!(memory.reminders(&[deadline(resets)], now()).len(), 1);
        assert!(
            memory
                .reminders(&[deadline(resets + TimeDelta::seconds(30))], now())
                .is_empty()
        );
        let next = now() + TimeDelta::seconds(7 * DAY);
        let clock = next - TimeDelta::seconds(DAY) + TimeDelta::seconds(1);
        assert_eq!(
            memory
                .reminders(&[deadline(next)], clock)
                .iter()
                .map(|r| r.stage)
                .collect::<Vec<_>>(),
            vec![DAY]
        );
    }

    // ResetReminderTests.persists
    #[test]
    fn persists() {
        let resets = now() + TimeDelta::seconds(HOUR / 2);
        let mut memory = ResetReminderMemory::new();
        let _ = memory.reminders(&[deadline(resets)], now());
        let bytes = memory.to_json().unwrap();
        let mut back = ResetReminderMemory::from_json(&bytes);
        assert_eq!(back, memory);
        assert!(
            back.reminders(&[deadline(resets)], now() + TimeDelta::seconds(60))
                .is_empty()
        );
        assert_eq!(
            ResetReminderMemory::from_json(b"{}"),
            ResetReminderMemory::new()
        );
        let mut value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        if let Some(object) = value.as_object_mut() {
            object.insert("addedLater".into(), serde_json::json!({"anything": 1}));
        }
        let widened = serde_json::to_vec(&value).unwrap();
        assert_eq!(ResetReminderMemory::from_json(&widened), memory);
    }

    // ResetReminderTests.creditStages
    #[test]
    fn credit_stages() {
        let account = codex();
        let first = ResetCredit {
            id: "a".into(),
            expires_at: now() + TimeDelta::seconds(DAY - 60),
        };
        let second = ResetCredit {
            id: "b".into(),
            expires_at: now() + TimeDelta::seconds(5 * DAY),
        };
        let mut memory = ResetReminderMemory::new();
        let deadlines = ResetReminderRule::credit_deadlines(
            &[first.clone(), second.clone()],
            &account,
            now(),
            now(),
        );
        assert_eq!(deadlines.len(), 2);
        let due = memory.reminders(&deadlines, now());
        assert_eq!(due.len(), 1);
        assert!(due[0].deadline.subject == ResetSubject::CreditExpiry { id: "a".into() });
        assert_eq!(due[0].stage, DAY);
        assert!(
            memory
                .reminders(&deadlines, now() + TimeDelta::seconds(60))
                .is_empty()
        );
        assert_eq!(
            memory.next_check(&deadlines, now()),
            Some(first.expires_at - TimeDelta::seconds(HOUR))
        );
        let later = first.expires_at - TimeDelta::seconds(HOUR) + TimeDelta::seconds(1);
        let fresh = ResetReminderRule::credit_deadlines(
            &[first.clone(), second.clone()],
            &account,
            later,
            later,
        );
        assert_eq!(
            memory
                .reminders(&fresh, later)
                .iter()
                .map(|r| r.stage)
                .collect::<Vec<_>>(),
            vec![HOUR]
        );
        assert!(
            ResetReminderRule::credit_deadlines(
                &[first.clone()],
                &account,
                now(),
                first.expires_at + TimeDelta::seconds(1)
            )
            .is_empty()
        );
        let stale = now() + TimeDelta::seconds(24 * HOUR + 1);
        assert!(ResetReminderRule::credit_deadlines(&[second], &account, now(), stale).is_empty());
    }

    // ResetReminderTests.heldCreditsWaitForAFreshAnswer
    #[test]
    fn held_credits_wait_for_a_fresh_answer() {
        let account = codex();
        let shown: BTreeSet<String> = [account.id()].into_iter().collect();
        let credit = ResetCredit {
            id: "a".into(),
            expires_at: now() + TimeDelta::seconds(DAY - 60),
        };
        let mut held = HeldResetCredits::new();
        held.reminder(true, now());
        held.record(Some(&[credit.clone()]), &account, now());
        assert_eq!(held.deadlines(&shown, now()).len(), 1);
        held.reminder(false, now() + TimeDelta::seconds(60));
        let back = now() + TimeDelta::seconds(2 * HOUR);
        held.reminder(true, back);
        assert!(held.deadlines(&shown, back).is_empty());
        held.record(Some(&[]), &account, back + TimeDelta::seconds(5));
        assert!(
            held.deadlines(&shown, back + TimeDelta::seconds(5))
                .is_empty()
        );
        let later = ResetCredit {
            id: "b".into(),
            expires_at: back + TimeDelta::seconds(DAY),
        };
        held.record(Some(&[later]), &account, back + TimeDelta::seconds(10));
        assert!(
            held.deadlines(&shown, back + TimeDelta::seconds(10))[0].subject
                == ResetSubject::CreditExpiry { id: "b".into() }
        );
        assert!(
            held.deadlines(&BTreeSet::new(), back + TimeDelta::seconds(10))
                .is_empty()
        );
    }

    // AlertAccountInvalidationTests.scopedForget
    #[test]
    fn forget_is_scoped() {
        let primary = codex();
        let work = AccountKey {
            provider: ProviderId::Codex,
            slot: "work".into(),
        };
        let at = now() + TimeDelta::seconds(HOUR);
        let mut reminders = ResetReminderMemory::new();
        let mut said = |account: &AccountKey, id: &str, secs: i64| {
            let d = ResetDeadline {
                account: account.clone(),
                subject: ResetSubject::CreditExpiry { id: id.into() },
                at,
            };
            reminders.said.insert(
                d.key(),
                Said {
                    at,
                    stages: vec![DAY],
                },
            );
            let _ = secs;
        };
        said(&primary, "credit-a", 0);
        said(&work, "credit-a", 0);
        reminders.forget(&primary);
        assert_eq!(reminders.said.len(), 1);
        let longer = AccountKey {
            provider: ProviderId::Codex,
            slot: "work-extra".into(),
        };
        let d = ResetDeadline {
            account: longer.clone(),
            subject: ResetSubject::CreditExpiry { id: "c".into() },
            at,
        };
        let mut other = ResetReminderMemory::new();
        other.said.insert(d.key(), Said { at, stages: vec![] });
        other.forget(&work);
        assert_eq!(other.said.len(), 1);

        let mut held = HeldResetCredits::new();
        held.reminder(true, now());
        held.record(
            Some(&[ResetCredit {
                id: "primary".into(),
                expires_at: now() + TimeDelta::seconds(DAY),
            }]),
            &primary,
            now(),
        );
        held.record(
            Some(&[ResetCredit {
                id: "work".into(),
                expires_at: now() + TimeDelta::seconds(2 * DAY),
            }]),
            &work,
            now(),
        );
        held.forget(&primary);
        assert!(
            held.deadlines(&[primary.id()].into_iter().collect(), now())
                .is_empty()
        );
        assert!(
            held.deadlines(&[work.id()].into_iter().collect(), now())
                .first()
                .map(|d| d.subject.clone())
                == Some(ResetSubject::CreditExpiry { id: "work".into() })
        );
    }
}

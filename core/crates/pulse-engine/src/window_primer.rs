//! When Pulse sends a first message after a usage window resets.
use crate::{AccountKey, Instant, Kind, ProviderId, UsageWindow};
use chrono::{Duration, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const GRACE_SECONDS: i64 = 60;
pub const IDLE_FRESHNESS_SECONDS: i64 = 5 * 60;
pub const REFRESH_RETRY_SECONDS: i64 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrimerHours {
    pub start: i32,
    pub end: i32,
}

impl Default for PrimerHours {
    fn default() -> Self {
        Self { start: 7, end: 23 }
    }
}

impl PrimerHours {
    pub fn new(start: i32, end: i32) -> Self {
        Self { start, end }
    }

    pub fn contains_hour(&self, hour: i32) -> bool {
        if self.start == self.end {
            return true;
        }
        if self.start < self.end {
            hour >= self.start && hour < self.end
        } else {
            hour >= self.start || hour < self.end
        }
    }

    pub fn contains<Z: TimeZone>(&self, date: Instant, zone: Z) -> bool {
        self.contains_hour(date.with_timezone(&zone).hour() as i32)
    }

    /// The next moment at or after `date` inside these hours.
    pub fn next<Z: TimeZone + Copy>(&self, date: Instant, zone: Z) -> Instant {
        if self.contains(date, zone) {
            return date;
        }
        // Like `Calendar.date(bySettingHour:)`: a wall time skipped by a clock
        // change moves to the next one that exists, a repeated one is the first.
        let at = |wall: chrono::NaiveDateTime| {
            (0..=180).find_map(|minute| {
                zone.from_local_datetime(&(wall + Duration::minutes(minute)))
                    .earliest()
                    .map(|dt| dt.with_timezone(&chrono::Utc))
            })
        };
        let day = date.with_timezone(&zone).date_naive();
        let today = day
            .and_hms_opt(self.start.rem_euclid(24) as u32, 0, 0)
            .and_then(at)
            .unwrap_or(date);
        if today > date {
            return today;
        }
        // Tomorrow is a day after today's answer, so it keeps the hour today
        // was moved to where a clock change skipped the one asked for.
        at(today.with_timezone(&zone).naive_local() + Duration::days(1)).unwrap_or(today)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimerOutcome {
    Sent,
    TimedOut,
    Failed,
    ToolMissing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrimerRun {
    pub date: Instant,
    pub outcome: PrimerOutcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrimerReset {
    #[serde(with = "crate::swift_date")]
    pub date: Instant,
    #[serde(with = "crate::swift_date")]
    pub seen_at: Instant,
}

#[derive(Clone, Default)]
pub struct WindowState {
    pub reset: Option<PrimerReset>,
    clock_armed: bool,
    current: Option<UsageWindow>,
    nil_since: Option<Instant>,
}

impl WindowState {
    pub fn new(reset: Option<PrimerReset>) -> Self {
        Self {
            reset,
            clock_armed: false,
            current: None,
            nil_since: None,
        }
    }

    /// A state the caller keeps between calls (the Mac keeps its own).
    pub fn restore(
        reset: Option<PrimerReset>,
        clock_armed: bool,
        current: Option<UsageWindow>,
        nil_since: Option<Instant>,
    ) -> Self {
        Self {
            reset,
            clock_armed,
            current,
            nil_since,
        }
    }

    pub fn clock_armed(&self) -> bool {
        self.clock_armed
    }

    pub fn nil_since(&self) -> Option<Instant> {
        self.nil_since
    }

    pub fn record(
        &mut self,
        window: Option<&UsageWindow>,
        received_at: Instant,
        now: Instant,
        last: Option<&PrimerRun>,
    ) {
        self.current = window.cloned();
        let Some(window) = window else {
            self.nil_since = None;
            return;
        };
        let Some(date) = window.resets_at else {
            if self.nil_since.is_none() {
                self.nil_since = Some(now);
            }
            return;
        };
        self.nil_since = None;
        if date <= now {
            return;
        }
        self.clock_armed = true;
        if let Some(reset) = self.reset {
            if reset.date == date {
                let keep =
                    last.is_some_and(|last| reset.seen_at <= last.date && received_at > last.date);
                if !keep {
                    return;
                }
            }
        }
        self.reset = Some(PrimerReset {
            date,
            seen_at: received_at,
        });
    }

    fn idle_start(&self, last: Option<&PrimerRun>, now: Instant) -> Option<Instant> {
        let current = self.current.as_ref()?;
        if let Some(reset_at) = current.resets_at {
            if reset_at > now {
                return None;
            }
        }
        let since = current.resets_at.or(self.nil_since)?;
        let idle = since + chrono::TimeDelta::seconds(GRACE_SECONDS);
        let Some(last) = last else {
            return Some(idle);
        };
        let reset = self.reset?;
        if reset.date <= last.date {
            return None;
        }
        match last.outcome {
            PrimerOutcome::Sent => {
                if reset.seen_at > last.date {
                    Some(idle.max(reset.date + chrono::TimeDelta::seconds(GRACE_SECONDS)))
                } else {
                    None
                }
            }
            PrimerOutcome::ToolMissing | PrimerOutcome::Failed | PrimerOutcome::TimedOut => {
                Some(idle.max(reset.date + chrono::TimeDelta::seconds(GRACE_SECONDS)))
            }
        }
    }

    pub fn due_by_clock(
        &self,
        last: Option<&PrimerRun>,
        now: Instant,
        hours: PrimerHours,
        offset: impl TimeZone + Copy,
    ) -> bool {
        if !self.clock_armed {
            return false;
        }
        let Some(reset) = self.reset else {
            return false;
        };
        if last.is_some_and(|last| reset.date <= last.date) {
            return false;
        }
        WindowPrimer::is_due(Some(reset.date), self.current.as_ref(), now, hours, offset)
    }

    pub fn next_start(
        &self,
        last: Option<&PrimerRun>,
        now: Instant,
        hours: PrimerHours,
        offset: impl TimeZone + Copy,
    ) -> Option<Instant> {
        let allowed = |date: Instant| hours.next(now.max(date), offset);
        let idle = self.idle_start(last, now).map(&allowed);
        let Some(reset) = self.reset else {
            return idle;
        };
        if !self.clock_armed || last.is_some_and(|last| reset.date <= last.date) {
            return idle;
        }
        let clock = allowed(reset.date + chrono::TimeDelta::seconds(GRACE_SECONDS));
        if !WindowPrimer::is_due(
            Some(reset.date),
            self.current.as_ref(),
            clock,
            hours,
            offset,
        ) {
            return idle;
        }
        Some(match idle {
            Some(idle) => clock.min(idle),
            None => clock,
        })
    }
}

pub struct WindowPrimer;

impl WindowPrimer {
    pub fn providers() -> [ProviderId; 2] {
        [ProviderId::ClaudeCode, ProviderId::Codex]
    }

    pub fn needs_fresh_reading(
        due_by_clock: bool,
        received_at: Option<Instant>,
        now: Instant,
    ) -> bool {
        if due_by_clock {
            return false;
        }
        let Some(received_at) = received_at else {
            return true;
        };
        (now - received_at).as_seconds_f64() > IDLE_FRESHNESS_SECONDS as f64
    }

    pub fn eligible(window: &UsageWindow, provider: ProviderId) -> bool {
        if window.scope.is_some() || window.estimate.is_some() {
            return false;
        }
        match provider {
            ProviderId::ClaudeCode => window.kind == Kind::FiveHour,
            ProviderId::Codex => matches!(window.kind, Kind::FiveHour | Kind::Weekly),
            _ => false,
        }
    }

    pub fn is_due(
        reset: Option<Instant>,
        current: Option<&UsageWindow>,
        now: Instant,
        hours: PrimerHours,
        offset: impl TimeZone + Copy,
    ) -> bool {
        let Some(reset) = reset else {
            return false;
        };
        let after_grace = reset + chrono::TimeDelta::seconds(GRACE_SECONDS);
        if now < after_grace || !hours.contains(now, offset) {
            return false;
        }
        if let Some(next) = current.and_then(|window| window.resets_at) {
            if next > after_grace {
                return false;
            }
        }
        true
    }

    pub fn kept<V: Clone>(
        resets: &BTreeMap<String, V>,
        starting: &[ProviderId],
    ) -> BTreeMap<String, V> {
        let prefixes: Vec<String> = starting
            .iter()
            .map(|provider| format!("{}|", AccountKey::primary(*provider).id()))
            .collect();
        resets
            .iter()
            .filter(|(key, _)| prefixes.iter().any(|prefix| key.starts_with(prefix)))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }

    pub fn take_due(
        starts: &BTreeMap<String, Instant>,
        now: Instant,
        windows: &mut BTreeMap<String, WindowState>,
    ) -> bool {
        let due: Vec<String> = starts
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(key, _)| key.clone())
            .collect();
        for key in &due {
            windows.remove(key);
        }
        !due.is_empty()
    }

    pub fn starting_providers(
        providers: &[ProviderId],
        enabled: &dyn Fn(ProviderId) -> bool,
    ) -> Vec<ProviderId> {
        providers.iter().copied().filter(|p| enabled(*p)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AccountKey, Instant, ProviderId, UsageWindow};
    use chrono::{FixedOffset, TimeDelta, TimeZone};

    // WindowPrimerTests: fixed 2026-10-01 UTC times and original expectations.
    fn calendar_at(hour: i32, minute: i32, day: u32) -> Instant {
        utc()
            .with_ymd_and_hms(2026, 10, day, hour.unsigned_abs(), minute as u32, 0)
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }

    fn window(kind: Kind, resets: Option<Instant>, scope: Option<&str>) -> UsageWindow {
        UsageWindow {
            scope: scope.map(str::to_owned),
            resets_at: resets,
            ..UsageWindow::new("w", kind, 0., 18_000, None)
        }
        .with_kind_fix(kind)
    }

    trait WithKind {
        fn with_kind_fix(self, kind: Kind) -> Self;
    }
    impl WithKind for UsageWindow {
        fn with_kind_fix(mut self, kind: Kind) -> Self {
            self.kind = kind;
            self
        }
    }

    fn at(year: i32, month: u32, day: u32, hour: u32) -> Instant {
        utc()
            .with_ymd_and_hms(year, month, day, hour, 0, 0)
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    fn state(row: Option<&UsageWindow>, at_date: Instant, last: Option<&PrimerRun>) -> WindowState {
        let mut state = WindowState::new(None);
        state.record(row, at_date, at_date, last);
        state
    }

    fn next(state: &WindowState, date: Instant, last: Option<&PrimerRun>) -> Option<Instant> {
        state.next_start(last, date, PrimerHours::default(), utc())
    }

    // WindowPrimerTests.freshReading
    #[test]
    fn fresh_reading() {
        let read = at(2026, 10, 1, 0);
        assert!(WindowPrimer::needs_fresh_reading(
            false,
            Some(read),
            calendar_at(7, 0, 1)
        ));
        assert!(!WindowPrimer::needs_fresh_reading(
            false,
            Some(calendar_at(6, 58, 1)),
            calendar_at(7, 0, 1)
        ));
        assert!(WindowPrimer::needs_fresh_reading(
            false,
            None,
            calendar_at(7, 0, 1)
        ));
        assert!(!WindowPrimer::needs_fresh_reading(
            true,
            Some(read),
            calendar_at(7, 0, 1)
        ));
    }

    // WindowPrimerTests.dueByClock
    #[test]
    fn due_by_clock() {
        let mut seen = WindowState::new(None);
        seen.record(
            Some(&window(Kind::FiveHour, Some(at(2026, 10, 1, 9)), None)),
            calendar_at(8, 0, 1),
            calendar_at(8, 0, 1),
            None,
        );
        assert!(!seen.due_by_clock(None, calendar_at(9, 0, 1), PrimerHours::default(), utc()));
        assert!(seen.due_by_clock(None, calendar_at(9, 2, 1), PrimerHours::default(), utc()));
        let mut idle = WindowState::new(None);
        idle.record(
            Some(&window(Kind::FiveHour, None, None)),
            calendar_at(8, 0, 1),
            calendar_at(8, 0, 1),
            None,
        );
        assert!(!idle.due_by_clock(None, calendar_at(9, 2, 1), PrimerHours::default(), utc()));
    }

    // WindowPrimerTests.hoursContain
    #[test]
    fn hours_contain() {
        let day = PrimerHours::new(7, 23);
        assert!(day.contains(at(2026, 10, 1, 7), utc()));
        assert!(!day.contains(at(2026, 10, 1, 23), utc()));
        assert!(!day.contains(at(2026, 10, 1, 3), utc()));
        let night = PrimerHours::new(22, 6);
        assert!(night.contains(at(2026, 10, 1, 23), utc()));
        assert!(night.contains(at(2026, 10, 1, 2), utc()));
        assert!(!night.contains(at(2026, 10, 1, 12), utc()));
        assert!(PrimerHours::new(9, 9).contains(at(2026, 10, 1, 3), utc()));
    }

    // WindowPrimerTests.nextStart
    #[test]
    fn next_start_hours() {
        let day = PrimerHours::new(7, 23);
        assert_eq!(day.next(at(2026, 10, 1, 3), utc()), at(2026, 10, 1, 7));
        assert_eq!(day.next(calendar_at(23, 30, 1), utc()), at(2026, 10, 2, 7));
        assert_eq!(day.next(at(2026, 10, 1, 12), utc()), at(2026, 10, 1, 12));
    }

    // WindowPrimerTests.dueAfterReset
    #[test]
    fn due_after_reset() {
        let hours = PrimerHours::new(7, 23);
        let reset = at(2026, 10, 1, 10);
        assert!(!WindowPrimer::is_due(
            Some(reset),
            None,
            at(2026, 10, 1, 10),
            hours,
            utc()
        ));
        assert!(WindowPrimer::is_due(
            Some(reset),
            None,
            calendar_at(10, 2, 1),
            hours,
            utc()
        ));
        assert!(!WindowPrimer::is_due(
            None,
            None,
            calendar_at(10, 2, 1),
            hours,
            utc()
        ));
    }

    // WindowPrimerTests.notDueOutsideHours
    #[test]
    fn not_due_outside_hours() {
        assert!(!WindowPrimer::is_due(
            Some(at(2026, 10, 1, 1)),
            None,
            at(2026, 10, 1, 2),
            PrimerHours::new(7, 23),
            utc()
        ));
    }

    // WindowPrimerTests.notDueWhenAlreadyStarted
    #[test]
    fn not_due_when_already_started() {
        let hours = PrimerHours::new(7, 23);
        let reset = at(2026, 10, 1, 10);
        let restarted = window(Kind::FiveHour, Some(calendar_at(15, 30, 1)), None);
        assert!(!WindowPrimer::is_due(
            Some(reset),
            Some(&restarted),
            at(2026, 10, 1, 11),
            hours,
            utc()
        ));
        let stale = window(Kind::FiveHour, Some(reset), None);
        assert!(WindowPrimer::is_due(
            Some(reset),
            Some(&stale),
            at(2026, 10, 1, 11),
            hours,
            utc()
        ));
    }

    // WindowPrimerTests.nilResetGrace
    #[test]
    fn nil_reset_grace() {
        let now = at(2026, 10, 1, 10);
        let idle = window(Kind::FiveHour, None, None);
        let mut observed = state(Some(&idle), now, None);
        let later = now + TimeDelta::seconds(59);
        observed.record(Some(&idle), later, later, None);
        assert_eq!(next(&observed, later, None), Some(calendar_at(10, 1, 1)));
        assert_eq!(
            next(&observed, calendar_at(10, 1, 1), None),
            Some(calendar_at(10, 1, 1))
        );
        observed.record(None, later, later, None);
        assert_eq!(next(&observed, calendar_at(10, 1, 1), None), None);
        observed.record(
            Some(&idle),
            calendar_at(10, 2, 1),
            calendar_at(10, 2, 1),
            None,
        );
        assert_eq!(
            next(&observed, calendar_at(10, 2, 1), None),
            Some(calendar_at(10, 3, 1))
        );
    }

    // WindowPrimerTests.countdownDuringGrace
    #[test]
    fn countdown_during_grace() {
        let mut observed = state(
            Some(&window(Kind::FiveHour, None, None)),
            at(2026, 10, 1, 10),
            None,
        );
        let later = at(2026, 10, 1, 10) + TimeDelta::seconds(15);
        observed.record(
            Some(&window(Kind::FiveHour, Some(calendar_at(15, 0, 1)), None)),
            later,
            later,
            None,
        );
        assert_eq!(
            next(&observed, calendar_at(10, 1, 1), None),
            Some(calendar_at(15, 1, 1))
        );
    }

    // WindowPrimerTests.clockSurvivesMissingRow
    #[test]
    fn clock_survives_missing_row() {
        let mut observed = state(
            Some(&window(Kind::FiveHour, Some(calendar_at(11, 0, 1)), None)),
            at(2026, 10, 1, 10),
            None,
        );
        observed.record(None, calendar_at(10, 30, 1), calendar_at(10, 30, 1), None);
        assert_eq!(
            next(&observed, calendar_at(10, 30, 1), None),
            Some(calendar_at(11, 1, 1))
        );
        assert_eq!(
            next(&observed, calendar_at(11, 1, 1), None),
            Some(calendar_at(11, 1, 1))
        );
    }

    // WindowPrimerTests.pastResetGrace
    #[test]
    fn past_reset_grace() {
        let reset = at(2026, 10, 1, 10);
        let row = window(Kind::FiveHour, Some(reset), None);
        let just_after = reset + TimeDelta::seconds(59);
        assert_eq!(
            next(&state(Some(&row), just_after, None), just_after, None),
            Some(calendar_at(10, 1, 1))
        );
        assert_eq!(
            next(
                &state(Some(&row), just_after, None),
                calendar_at(10, 2, 1),
                None
            ),
            Some(calendar_at(10, 2, 1))
        );
        assert_eq!(state(Some(&row), just_after, None).reset, None);
    }

    // WindowPrimerTests.unchangedIdleDoesNotRearm
    #[test]
    fn unchanged_idle_does_not_rearm() {
        let now = at(2026, 10, 1, 12);
        for outcome in [
            PrimerOutcome::Sent,
            PrimerOutcome::Failed,
            PrimerOutcome::ToolMissing,
            PrimerOutcome::TimedOut,
        ] {
            let last = PrimerRun {
                date: at(2026, 10, 1, 10),
                outcome,
            };
            for reset in [None, Some(calendar_at(11, 0, 1)), Some(Instant::UNIX_EPOCH)] {
                let observed = state(Some(&window(Kind::FiveHour, reset, None)), now, Some(&last));
                assert_eq!(next(&observed, calendar_at(12, 2, 1), Some(&last)), None);
            }
            let mut old = state(
                Some(&window(Kind::FiveHour, Some(calendar_at(9, 0, 1)), None)),
                calendar_at(8, 0, 1),
                None,
            );
            old.record(
                Some(&window(Kind::FiveHour, None, None)),
                now,
                now,
                Some(&last),
            );
            assert_eq!(next(&old, calendar_at(12, 2, 1), Some(&last)), None);
        }
    }

    // WindowPrimerTests.nextResetAfterFailure
    #[test]
    fn next_reset_after_failure() {
        for outcome in [
            PrimerOutcome::Failed,
            PrimerOutcome::ToolMissing,
            PrimerOutcome::TimedOut,
        ] {
            let last = PrimerRun {
                date: at(2026, 10, 1, 10),
                outcome,
            };
            let mut observed = state(
                Some(&window(Kind::FiveHour, Some(calendar_at(12, 0, 1)), None)),
                at(2026, 10, 1, 11),
                Some(&last),
            );
            let idle = window(Kind::FiveHour, Some(Instant::UNIX_EPOCH), None);
            observed.record(
                Some(&idle),
                calendar_at(11, 1, 1),
                calendar_at(11, 1, 1),
                Some(&last),
            );
            assert_eq!(
                next(&observed, calendar_at(11, 1, 1), Some(&last)),
                Some(calendar_at(12, 1, 1))
            );
            assert_eq!(
                next(&observed, calendar_at(12, 1, 1), Some(&last)),
                Some(calendar_at(12, 1, 1))
            );
            let mut relaunched = WindowState::new(observed.reset);
            assert_eq!(next(&relaunched, calendar_at(13, 0, 1), Some(&last)), None);
            relaunched.record(
                Some(&idle),
                calendar_at(13, 0, 1),
                calendar_at(13, 0, 1),
                Some(&last),
            );
            assert_eq!(
                next(&relaunched, calendar_at(13, 0, 1), Some(&last)),
                Some(calendar_at(13, 0, 1))
            );
        }
    }

    // WindowPrimerTests.completedCycleAfterSuccess
    #[test]
    fn completed_cycle_after_success() {
        let last = PrimerRun {
            date: at(2026, 10, 1, 10),
            outcome: PrimerOutcome::Sent,
        };
        let countdown = window(Kind::FiveHour, Some(calendar_at(15, 0, 1)), None);
        let idle = window(Kind::FiveHour, Some(Instant::UNIX_EPOCH), None);
        let mut observed = state(Some(&countdown), calendar_at(9, 0, 1), None);
        observed.record(
            Some(&countdown),
            calendar_at(9, 0, 1),
            at(2026, 10, 1, 11),
            Some(&last),
        );
        let mut relaunched = WindowState::new(observed.reset);
        relaunched.record(
            Some(&idle),
            calendar_at(16, 0, 1),
            calendar_at(16, 0, 1),
            Some(&last),
        );
        assert_eq!(next(&relaunched, calendar_at(16, 0, 1), Some(&last)), None);
        observed.record(
            Some(&countdown),
            at(2026, 10, 1, 11),
            at(2026, 10, 1, 11),
            Some(&last),
        );
        relaunched = WindowState::new(observed.reset);
        assert_eq!(next(&relaunched, calendar_at(16, 0, 1), Some(&last)), None);
        relaunched.record(
            Some(&idle),
            calendar_at(16, 0, 1),
            calendar_at(16, 0, 1),
            Some(&last),
        );
        assert_eq!(
            next(&relaunched, calendar_at(16, 0, 1), Some(&last)),
            Some(calendar_at(16, 0, 1))
        );
    }

    // WindowPrimerTests.contradictoryReadingAfterSuccess
    #[test]
    fn contradictory_reading_after_success() {
        let last = PrimerRun {
            date: at(2026, 10, 1, 10),
            outcome: PrimerOutcome::Sent,
        };
        let mut observed = state(
            Some(&window(Kind::FiveHour, Some(calendar_at(15, 0, 1)), None)),
            calendar_at(10, 1, 1),
            Some(&last),
        );
        observed.record(
            Some(&window(Kind::FiveHour, None, None)),
            at(2026, 10, 1, 11),
            at(2026, 10, 1, 11),
            Some(&last),
        );
        assert_eq!(
            next(&observed, calendar_at(11, 1, 1), Some(&last)),
            Some(calendar_at(15, 1, 1))
        );
    }

    // WindowPrimerTests.siblingResetDuringAttempt
    #[test]
    fn sibling_reset_during_attempt() {
        let weekly_reset = at(2026, 10, 1, 10) + TimeDelta::seconds(30);
        let last = PrimerRun {
            date: at(2026, 10, 1, 10),
            outcome: PrimerOutcome::TimedOut,
        };
        let mut week = state(
            Some(&window(Kind::Weekly, Some(weekly_reset), None)),
            calendar_at(9, 0, 1),
            None,
        );
        week.record(
            Some(&window(Kind::Weekly, Some(weekly_reset), None)),
            calendar_at(10, 3, 1),
            calendar_at(10, 3, 1),
            Some(&last),
        );
        assert_eq!(
            next(&week, calendar_at(10, 3, 1), Some(&last)),
            Some(calendar_at(10, 3, 1))
        );
    }

    // WindowPrimerTests.siblingCountdownSurvives
    #[test]
    fn sibling_countdown_survives() {
        let now = at(2026, 10, 1, 12);
        let idle = window(Kind::FiveHour, Some(calendar_at(11, 0, 1)), None);
        let weekly = window(Kind::Weekly, Some(calendar_at(18, 0, 1)), None);
        let mut windows: BTreeMap<String, WindowState> = BTreeMap::new();
        windows.insert("five".into(), state(Some(&idle), now, None));
        windows.insert("week".into(), state(Some(&weekly), now, None));
        let starts: BTreeMap<String, Instant> = windows
            .iter()
            .filter_map(|(key, state)| {
                state
                    .next_start(None, now, PrimerHours::default(), utc())
                    .map(|at| (key.clone(), at))
            })
            .collect();
        assert_eq!(starts.get("five"), Some(&now));
        assert_eq!(starts.get("week"), Some(&calendar_at(18, 1, 1)));
        assert!(WindowPrimer::take_due(&starts, now, &mut windows));
        assert_eq!(
            windows.keys().cloned().collect::<Vec<_>>(),
            vec!["week".to_string()]
        );
        let last = PrimerRun {
            date: now,
            outcome: PrimerOutcome::Sent,
        };
        windows.insert(
            "five".into(),
            state(Some(&idle), calendar_at(12, 2, 1), Some(&last)),
        );
        if let Some(week) = windows.get_mut("week") {
            week.record(
                Some(&weekly),
                calendar_at(12, 2, 1),
                calendar_at(12, 2, 1),
                Some(&last),
            );
        }
        let after: BTreeMap<String, Instant> = windows
            .iter()
            .filter_map(|(key, state)| {
                state
                    .next_start(
                        Some(&last),
                        calendar_at(12, 2, 1),
                        PrimerHours::default(),
                        utc(),
                    )
                    .map(|at| (key.clone(), at))
            })
            .collect();
        assert_eq!(after.len(), 1);
        assert_eq!(after.get("week"), Some(&calendar_at(18, 1, 1)));
    }

    // WindowPrimerTests.eligibility
    #[test]
    fn eligibility() {
        assert!(WindowPrimer::eligible(
            &window(Kind::FiveHour, None, None),
            ProviderId::ClaudeCode
        ));
        assert!(!WindowPrimer::eligible(
            &window(Kind::Weekly, None, None),
            ProviderId::ClaudeCode
        ));
        assert!(WindowPrimer::eligible(
            &window(Kind::FiveHour, None, None),
            ProviderId::Codex
        ));
        assert!(WindowPrimer::eligible(
            &window(Kind::Weekly, None, None),
            ProviderId::Codex
        ));
        assert!(!WindowPrimer::eligible(
            &window(Kind::Weekly, None, Some("Spark")),
            ProviderId::Codex
        ));
        assert!(!WindowPrimer::eligible(
            &window(Kind::FiveHour, None, None),
            ProviderId::Cursor
        ));
        let mut estimate = window(Kind::FiveHour, None, None);
        estimate.estimate = Some(crate::Estimate::PlanPrice);
        assert!(!WindowPrimer::eligible(&estimate, ProviderId::Codex));
    }

    // WindowPrimerTests.switchedOffForgetsResets
    #[test]
    fn switched_off_forgets_resets() {
        let reset = at(2026, 10, 1, 10);
        let claude = AccountKey::primary(ProviderId::ClaudeCode).id();
        let codex = AccountKey::primary(ProviderId::Codex).id();
        let noted: BTreeMap<String, Instant> = [
            (format!("{claude}|five_hour"), reset),
            (format!("{codex}|primary"), reset),
            (format!("{codex}|secondary"), reset),
        ]
        .into_iter()
        .collect();
        let kept = WindowPrimer::kept(&noted, &[ProviderId::Codex]);
        assert_eq!(kept.len(), 2);
        assert!(kept.contains_key(&format!("{codex}|primary")));
        assert!(kept.contains_key(&format!("{codex}|secondary")));
        assert!(WindowPrimer::kept(&noted, &[]).is_empty());
    }
}

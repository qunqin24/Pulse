//! Time-series samples of provider-reported quota percentages.
use crate::{
    AccountKey, BalanceDenominator, Estimate, Instant, Kind, ProviderUsage, State, UsageRoute,
    UsageScope, UsageWindow,
};
use chrono::TimeDelta;
use pulse_platform::Storage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const RETENTION_SECONDS: i64 = 8 * 86_400;
pub const COALESCE_INTERVAL_SECONDS: f64 = 60.;
pub const COMPACTION_THRESHOLD: usize = 4_096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuotaCurveSpan {
    #[default]
    CurrentWindow,
    Day,
    Week,
}

impl QuotaCurveSpan {
    pub fn duration(self) -> Option<i64> {
        match self {
            Self::CurrentWindow => None,
            Self::Day => Some(24 * 3600),
            Self::Week => Some(7 * 86_400),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    #[serde(with = "crate::swift_date")]
    pub at: Instant,
    pub used_fraction: f64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "optional_swift_date"
    )]
    pub resets_at: Option<Instant>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "cycleID")]
    pub cycle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate: Option<Estimate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance_denominator: Option<BalanceDenominator>,
    pub cycle: i32,
}

impl Point {
    pub fn new(
        at: Instant,
        used_fraction: f64,
        resets_at: Option<Instant>,
        cycle_id: Option<String>,
        estimate: Option<Estimate>,
        balance_denominator: Option<BalanceDenominator>,
        cycle: i32,
    ) -> Self {
        Self {
            at,
            used_fraction,
            resets_at,
            cycle_id,
            estimate,
            balance_denominator,
            cycle,
        }
    }

    pub fn display_fraction(&self, remaining: bool) -> f64 {
        if !self.used_fraction.is_finite() {
            return 0.;
        }
        let clamped = self.used_fraction.clamp(0., 1.);
        if remaining { 1. - clamped } else { clamped }
    }
}

#[derive(Clone, PartialEq)]
pub struct Series {
    pub segments: Vec<Vec<Point>>,
    pub domain: Option<(Instant, Instant)>,
}

impl Series {
    pub fn empty() -> Self {
        Self {
            segments: vec![],
            domain: None,
        }
    }

    pub fn points(&self) -> Vec<Point> {
        self.segments.iter().flatten().cloned().collect()
    }

    pub fn first(&self) -> Option<&Point> {
        self.segments.first().and_then(|s| s.first())
    }

    pub fn latest(&self) -> Option<&Point> {
        self.segments.last().and_then(|s| s.last())
    }

    pub fn is_drawable(&self) -> bool {
        let Some((start, end)) = self.domain else {
            return false;
        };
        if end <= start {
            return false;
        }
        self.segments.iter().any(|segment| {
            segment.len() >= 2
                && segment
                    .first()
                    .zip(segment.last())
                    .is_some_and(|(first, last)| last.at > first.at)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct StoredScope {
    route: UsageRoute,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    organization: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<String>,
}

impl From<&UsageScope> for StoredScope {
    fn from(scope: &UsageScope) -> Self {
        Self {
            route: scope.route,
            organization: scope.organization.clone(),
            identity: scope.identity.clone(),
        }
    }
}

impl From<StoredScope> for UsageScope {
    fn from(scope: StoredScope) -> Self {
        Self {
            route: scope.route,
            organization: scope.organization,
            identity: scope.identity,
        }
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct StoredAccount {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<StoredScope>,
    #[serde(default)]
    windows: BTreeMap<String, Vec<Point>>,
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

fn confirms_no_plan(reason: crate::Unavailability) -> bool {
    matches!(
        reason,
        crate::Unavailability::QoderNoCredits
            | crate::Unavailability::StepFunNoPlan
            | crate::Unavailability::ZaiNoCodingPlan
            | crate::Unavailability::XiaomiNoCodingPlan
            | crate::Unavailability::GrokBotNotIncluded
            | crate::Unavailability::NoPlan
    )
}

#[derive(Clone, Default)]
pub struct QuotaHistory {
    accounts: BTreeMap<String, StoredAccount>,
    storage_key: Option<String>,
    dirty: bool,
}

impl QuotaHistory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads a history file from bytes. A malformed file starts empty, as the
    /// Swift initializer does.
    pub fn from_json(bytes: &[u8]) -> Self {
        Self::try_from_json(bytes).unwrap_or_default()
    }

    pub fn try_from_json(bytes: &[u8]) -> Option<Self> {
        Some(Self {
            accounts: serde_json::from_slice(bytes).ok()?,
            ..Self::default()
        })
    }

    pub fn load(storage: &dyn Storage, key: &str) -> Self {
        let mut history = Self::new();
        if let Some(bytes) = storage.load(key) {
            if let Ok(accounts) = serde_json::from_slice::<BTreeMap<String, StoredAccount>>(&bytes)
            {
                history.accounts = accounts;
            }
        }
        history.storage_key = Some(key.to_owned());
        history
    }

    /// Writes the history to pulse-owned storage when a key was supplied.
    pub fn flush(&mut self, storage: &dyn Storage) -> bool {
        if !self.dirty {
            return true;
        }
        let Some(key) = self.storage_key.clone() else {
            return true;
        };
        let Ok(bytes) = serde_json::to_vec(&self.accounts) else {
            return false;
        };
        if storage.save(&key, Some(bytes)) {
            self.dirty = false;
            true
        } else {
            false
        }
    }

    pub fn encode_json(&self) -> Option<Vec<u8>> {
        serde_json::to_vec(&self.accounts).ok()
    }

    pub fn accounts_is_empty(&self) -> bool {
        self.accounts.is_empty()
    }

    /// Records a newly fetched reading for `account`.
    pub fn observe(&mut self, reading: &ProviderUsage, account: &AccountKey, now: Instant) {
        if let State::Unavailable { reason } = reading.state {
            if confirms_no_plan(reason) {
                self.forget(account);
                return;
            }
        }
        if reading.is_cached {
            return;
        }
        let Some(observed_at) = reading.observed_at else {
            return;
        };
        if now - observed_at > TimeDelta::hours(24) {
            return;
        }
        match reading.state {
            State::Live => {}
            State::Stale if reading.origin == Some(UsageRoute::AppCache) => {}
            _ => return,
        }

        let id = account.id();
        let mut entry = self.accounts.get(&id).cloned().unwrap_or_default();
        let mut changed = false;

        if reading.requires_scope_match() {
            let Some(scope) = &reading.source_scope else {
                return;
            };
            let stored_scope = StoredScope::from(scope);
            let stored_scope_value = Some(stored_scope.clone());
            if let Some(existing) = &entry.scope {
                let existing_scope: UsageScope = existing.clone().into();
                if !UsageScope::matches(Some(&existing_scope), Some(scope)) {
                    entry = StoredAccount {
                        scope: Some(stored_scope),
                        windows: BTreeMap::new(),
                    };
                    changed = true;
                }
            } else if entry.scope != stored_scope_value {
                entry.scope = stored_scope_value;
                changed = true;
            }
        }

        let cutoff = now.min(observed_at) - TimeDelta::seconds(RETENTION_SECONDS);
        for window in reading
            .windows
            .iter()
            .filter(|w| w.used_fraction.is_finite())
        {
            if let Some(resets) = window.resets_at {
                if resets <= observed_at {
                    continue;
                }
            }
            let old_len = entry.windows.get(&window.id).map_or(0, Vec::len);
            let mut samples = entry.windows.get(&window.id).cloned().unwrap_or_default();
            if samples.first().is_some_and(|oldest| oldest.at < cutoff) {
                samples.retain(|point| point.at >= cutoff);
            }
            if samples.len() != old_len {
                changed = true;
            }
            if let Some(last) = samples.last().cloned() {
                if observed_at < last.at {
                    continue;
                }
                if last.estimate != window.estimate
                    || last.balance_denominator != window.balance_denominator
                {
                    samples.clear();
                } else if observed_at == last.at {
                    if (last.used_fraction - window.used_fraction).abs() < 0.0001
                        && last.resets_at == window.resets_at
                        && last.cycle_id == window.cycle_id
                    {
                        if changed {
                            entry.windows.insert(window.id.clone(), samples);
                        }
                        continue;
                    }
                    let turned = Self::did_turn_over(window, observed_at, &last);
                    let replacement = Point::new(
                        observed_at,
                        window.used_fraction,
                        window.resets_at,
                        window.cycle_id.clone(),
                        window.estimate,
                        window.balance_denominator.clone(),
                        if turned { last.cycle + 1 } else { last.cycle },
                    );
                    if let Some(slot) = samples.last_mut() {
                        *slot = replacement;
                    }
                    entry.windows.insert(window.id.clone(), samples);
                    changed = true;
                    continue;
                }
            }

            let next_cycle = match samples.last() {
                Some(last) => {
                    let turned = Self::did_turn_over(window, observed_at, last);
                    if turned { last.cycle + 1 } else { last.cycle }
                }
                None => 0,
            };
            let candidate = Point::new(
                observed_at,
                window.used_fraction,
                window.resets_at,
                window.cycle_id.clone(),
                window.estimate,
                window.balance_denominator.clone(),
                next_cycle,
            );
            if samples.len() >= 2 {
                let mut rev = samples.iter().rev();
                let last = rev.next().cloned();
                let penult = rev.next().cloned();
                if let (Some(last), Some(penult)) = (last, penult)
                    && penult.cycle == candidate.cycle
                    && last.cycle == candidate.cycle
                    && (penult.used_fraction - last.used_fraction).abs() < 0.0001
                    && (last.used_fraction - candidate.used_fraction).abs() < 0.0001
                    && (candidate.at - penult.at).num_milliseconds() as f64 / 1000.
                        <= COALESCE_INTERVAL_SECONDS
                {
                    if let Some(slot) = samples.last_mut() {
                        *slot = candidate;
                    }
                } else {
                    samples.push(candidate);
                }
            } else {
                samples.push(candidate);
            }
            if samples.len() > COMPACTION_THRESHOLD {
                samples = Self::compacted(&samples);
            }
            entry.windows.insert(window.id.clone(), samples);
            changed = true;
        }

        if !changed {
            return;
        }
        if entry.windows.is_empty() && entry.scope.is_none() {
            self.accounts.remove(&id);
        } else {
            self.accounts.insert(id, entry);
        }
        self.prune_expired_accounts(cutoff);
        self.dirty = true;
    }

    /// Drops every stored sample for `account`.
    pub fn forget(&mut self, account: &AccountKey) {
        if self.accounts.remove(&account.id()).is_some() {
            self.dirty = true;
        }
    }

    pub fn series(
        &self,
        account: &AccountKey,
        window: &UsageWindow,
        span: QuotaCurveSpan,
        scope: Option<&UsageScope>,
        requires_scope_match: bool,
        now: Instant,
    ) -> Series {
        let Some(entry) = self.accounts.get(&account.id()) else {
            return Series::empty();
        };
        if requires_scope_match {
            let entry_scope: Option<UsageScope> = entry.scope.clone().map(Into::into);
            if !UsageScope::matches(scope, entry_scope.as_ref()) {
                return Series::empty();
            }
        }
        let stored: Vec<Point> = entry.windows.get(&window.id).cloned().unwrap_or_default();
        Self::series_of(stored, window, span, now)
    }

    /// One window's stored points, cut to what `span` draws.
    pub fn series_of(
        stored: Vec<Point>,
        window: &UsageWindow,
        span: QuotaCurveSpan,
        now: Instant,
    ) -> Series {
        let stored: Vec<Point> = stored
            .into_iter()
            .filter(|p| {
                p.estimate == window.estimate && p.balance_denominator == window.balance_denominator
            })
            .collect();
        let Some(latest) = stored.last().cloned() else {
            return Series::empty();
        };
        match span {
            QuotaCurveSpan::CurrentWindow => {
                if Self::did_turn_over(window, now.max(latest.at), &latest) {
                    return Series::empty();
                }
                let current: Vec<Point> = stored
                    .into_iter()
                    .filter(|p| p.cycle == latest.cycle)
                    .collect();
                let (Some(first), Some(last)) = (current.first(), current.last()) else {
                    return Series::empty();
                };
                let domain =
                    (current.len() >= 2 && last.at > first.at).then_some((first.at, last.at));
                Series {
                    segments: vec![current],
                    domain,
                }
            }
            QuotaCurveSpan::Day | QuotaCurveSpan::Week => {
                let length = span.duration().unwrap_or(86_400);
                let end = now.max(latest.at);
                let start = end - TimeDelta::seconds(length);
                let in_range: Vec<Point> = stored
                    .into_iter()
                    .filter(|p| p.at >= start && p.at <= end)
                    .collect();
                let segments = Self::group_by_cycle(&in_range);
                Series {
                    segments,
                    domain: Some((start, end)),
                }
            }
        }
    }

    pub fn did_turn_over(window: &UsageWindow, observed_at: Instant, previous: &Point) -> bool {
        if window.has_turned_over(previous.used_fraction, previous.resets_at) {
            return true;
        }
        if matches!(window.kind, Kind::Balance | Kind::TopUp) {
            return false;
        }
        if let Some(previous_reset) = previous.resets_at {
            if observed_at - previous_reset > TimeDelta::seconds(60) {
                return true;
            }
        }
        if let (Some(previous_id), Some(current_id)) = (&previous.cycle_id, &window.cycle_id) {
            if previous_id != current_id {
                return true;
            }
        }
        false
    }

    fn group_by_cycle(points: &[Point]) -> Vec<Vec<Point>> {
        let mut segments: Vec<Vec<Point>> = Vec::new();
        for point in points {
            if let Some(last_cycle) = segments
                .last()
                .and_then(|segment| segment.last())
                .map(|p| p.cycle)
            {
                if last_cycle == point.cycle {
                    if let Some(segment) = segments.last_mut() {
                        segment.push(point.clone());
                    }
                    continue;
                }
            }
            segments.push(vec![point.clone()]);
        }
        segments
    }

    pub fn compacted(points: &[Point]) -> Vec<Point> {
        let mut result = Vec::new();
        let mut start = 0usize;
        while start < points.len() {
            let Some(first) = points.get(start) else {
                break;
            };
            let end_time = (reference_seconds(first.at) / 900.).floor() + 1.;
            let end_time = end_time * 900.;
            let mut end = start + 1;
            let mut low = start;
            let mut high = start;
            while end < points.len() {
                let Some(current) = points.get(end) else {
                    break;
                };
                if current.cycle != first.cycle || reference_seconds(current.at) >= end_time {
                    break;
                }
                if let (Some(low_point), Some(high_point)) = (points.get(low), points.get(high)) {
                    if current.used_fraction < low_point.used_fraction {
                        low = end;
                    }
                    if current.used_fraction > high_point.used_fraction {
                        high = end;
                    }
                }
                end += 1;
            }
            let mut indices = [start, low, high, end - 1];
            indices.sort_unstable();
            let mut last_added: Option<usize> = None;
            for index in indices {
                if last_added == Some(index) {
                    continue;
                }
                if let Some(point) = points.get(index) {
                    result.push(point.clone());
                }
                last_added = Some(index);
            }
            start = end;
        }
        result
    }

    fn prune_expired_accounts(&mut self, cutoff: Instant) {
        let ids: Vec<String> = self.accounts.keys().cloned().collect();
        for id in ids {
            let Some(stored) = self.accounts.get_mut(&id) else {
                continue;
            };
            let mut changed = false;
            let window_ids: Vec<String> = stored.windows.keys().cloned().collect();
            for window_id in window_ids {
                let prune = stored
                    .windows
                    .get(&window_id)
                    .and_then(|list| list.first())
                    .is_some_and(|first| first.at < cutoff);
                if prune {
                    let kept: Vec<Point> = stored
                        .windows
                        .get(&window_id)
                        .map(|list| list.iter().filter(|p| p.at >= cutoff).cloned().collect())
                        .unwrap_or_default();
                    if kept.is_empty() {
                        stored.windows.remove(&window_id);
                    } else {
                        stored.windows.insert(window_id, kept);
                    }
                    changed = true;
                }
            }
            if (changed || stored.windows.is_empty()) && stored.windows.is_empty() {
                self.accounts.remove(&id);
            }
        }
    }
}

fn reference_seconds(at: Instant) -> f64 {
    (at.timestamp() - 978_307_200) as f64 + at.timestamp_subsec_nanos() as f64 / 1e9
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AccountKey, ProviderId};
    use chrono::TimeDelta;

    fn base() -> Instant {
        Instant::from_timestamp(1_800_000_000, 0).unwrap()
    }

    fn window_with(
        id: &str,
        kind: Kind,
        used: f64,
        resets_at: Option<Instant>,
        estimate: Option<Estimate>,
        cycle_id: Option<&str>,
    ) -> UsageWindow {
        UsageWindow {
            kind,
            resets_at,
            estimate,
            cycle_id: cycle_id.map(str::to_owned),
            ..UsageWindow::new(id, kind, used, 18_000, None)
        }
    }

    fn window(used: f64, resets_at: Option<Instant>) -> UsageWindow {
        window_with("fiveHour", Kind::FiveHour, used, resets_at, None, None)
    }

    fn reading(
        account: AccountKey,
        windows: Vec<UsageWindow>,
        at: Instant,
        state: State,
        is_cached: bool,
        origin: Option<UsageRoute>,
        scope: Option<UsageScope>,
    ) -> ProviderUsage {
        let mut usage = ProviderUsage::new(account, state, Some(at));
        usage.windows = windows;
        usage.is_cached = is_cached;
        usage.origin = origin;
        usage.source_scope = scope;
        usage
    }

    fn live(account: AccountKey, windows: Vec<UsageWindow>, at: Instant) -> ProviderUsage {
        reading(
            account,
            windows,
            at,
            State::Live,
            false,
            Some(UsageRoute::Endpoint),
            None,
        )
    }

    // QuotaHistoryTests.recordsAndPersists
    #[test]
    fn records_and_persists() {
        let account = AccountKey::primary(ProviderId::ClaudeCode);
        let reset = base() + TimeDelta::seconds(18_000);
        let mut history = QuotaHistory::new();
        history.observe(
            &live(account.clone(), vec![window(0.20, Some(reset))], base()),
            &account,
            base(),
        );
        history.observe(
            &reading(
                account.clone(),
                vec![window(0.20, Some(reset))],
                base() + TimeDelta::seconds(300),
                State::Stale,
                true,
                Some(UsageRoute::Endpoint),
                None,
            ),
            &account,
            base() + TimeDelta::seconds(300),
        );
        history.observe(
            &live(
                account.clone(),
                vec![window(0.58, Some(reset))],
                base() + TimeDelta::seconds(600),
            ),
            &account,
            base() + TimeDelta::seconds(600),
        );
        let bytes = history.encode_json().unwrap();
        let reloaded = QuotaHistory::from_json(&bytes);
        let series = reloaded.series(
            &account,
            &window(0.58, Some(reset)),
            QuotaCurveSpan::CurrentWindow,
            None,
            false,
            base() + TimeDelta::seconds(600),
        );
        assert!(series.is_drawable());
        assert_eq!(series.segments.len(), 1);
        let fractions: Vec<f64> = series.points().iter().map(|p| p.used_fraction).collect();
        assert_eq!(fractions, vec![0.20, 0.58]);
        assert_eq!(UsageWindow::percent_for(0.58, false), 58);
        assert_eq!(UsageWindow::percent_for(0.58, true), 42);
    }

    // QuotaHistoryTests.cycleTurnoverSplitsSegments
    #[test]
    fn cycle_turnover_splits_segments() {
        let mut history = QuotaHistory::new();
        let account = AccountKey::primary(ProviderId::Codex);
        let first_reset = base() + TimeDelta::seconds(3_600);
        let second_reset = base() + TimeDelta::seconds(21_600);
        history.observe(
            &live(
                account.clone(),
                vec![window(0.40, Some(first_reset))],
                base(),
            ),
            &account,
            base(),
        );
        history.observe(
            &live(
                account.clone(),
                vec![window(0.85, Some(first_reset))],
                base() + TimeDelta::seconds(1_800),
            ),
            &account,
            base() + TimeDelta::seconds(1_800),
        );
        let fresh = window(0.05, Some(second_reset));
        let before = history.series(
            &account,
            &fresh,
            QuotaCurveSpan::CurrentWindow,
            None,
            false,
            base() + TimeDelta::seconds(3_700),
        );
        assert!(before.points().is_empty());
        assert!(!before.is_drawable());
        history.observe(
            &live(
                account.clone(),
                vec![window(0.05, Some(second_reset))],
                base() + TimeDelta::seconds(3_700),
            ),
            &account,
            base() + TimeDelta::seconds(3_700),
        );
        history.observe(
            &live(
                account.clone(),
                vec![window(0.18, Some(second_reset))],
                base() + TimeDelta::seconds(5_400),
            ),
            &account,
            base() + TimeDelta::seconds(5_400),
        );
        let active = history.series(
            &account,
            &window(0.18, Some(second_reset)),
            QuotaCurveSpan::CurrentWindow,
            None,
            false,
            base() + TimeDelta::seconds(5_400),
        );
        assert_eq!(active.segments.len(), 1);
        assert_eq!(
            active
                .points()
                .iter()
                .map(|p| p.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.05, 0.18]
        );
        let day = history.series(
            &account,
            &window(0.18, Some(second_reset)),
            QuotaCurveSpan::Day,
            None,
            false,
            base() + TimeDelta::seconds(5_400),
        );
        assert!(day.is_drawable());
        assert_eq!(day.segments.len(), 2);
        assert_eq!(
            day.segments[0]
                .iter()
                .map(|p| p.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.40, 0.85]
        );
        assert_eq!(
            day.segments[1]
                .iter()
                .map(|p| p.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.05, 0.18]
        );
    }

    // QuotaHistoryTests.coalescesRapidIdenticalReadings
    #[test]
    fn coalesces_rapid_identical_readings() {
        let mut history = QuotaHistory::new();
        let account = AccountKey::primary(ProviderId::ClaudeCode);
        let reset = base() + TimeDelta::seconds(18_000);
        for offset in [0., 15., 30., 45.] {
            let t = base() + TimeDelta::milliseconds((offset * 1000.) as i64);
            history.observe(
                &live(account.clone(), vec![window(0.30, Some(reset))], t),
                &account,
                t,
            );
        }
        let series = history.series(
            &account,
            &window(0.30, Some(reset)),
            QuotaCurveSpan::CurrentWindow,
            None,
            false,
            base() + TimeDelta::seconds(45),
        );
        assert!(series.is_drawable());
        assert_eq!(series.points().len(), 2);
        assert_eq!(series.first().unwrap().at, base());
        assert_eq!(series.latest().unwrap().at, base() + TimeDelta::seconds(45));
    }

    // QuotaHistoryTests.scopeAndBasisIsolation
    #[test]
    fn scope_and_basis_isolation() {
        let mut history = QuotaHistory::new();
        let gateway = AccountKey::primary(ProviderId::Sub2api);
        let scope_a = UsageScope {
            route: UsageRoute::Endpoint,
            organization: Some("https://a.example".into()),
            identity: Some("hash-a".into()),
        };
        let scope_b = UsageScope {
            route: UsageRoute::Endpoint,
            organization: Some("https://b.example".into()),
            identity: Some("hash-b".into()),
        };
        let reset = base() + TimeDelta::seconds(86_400 * 10);
        let ancient = base() - TimeDelta::seconds(9 * 86_400);
        history.observe(
            &reading(
                gateway.clone(),
                vec![window(0.10, Some(reset))],
                ancient,
                State::Live,
                false,
                Some(UsageRoute::Endpoint),
                Some(scope_a.clone()),
            ),
            &gateway,
            ancient,
        );
        history.observe(
            &reading(
                gateway.clone(),
                vec![window(0.25, Some(reset))],
                base(),
                State::Live,
                false,
                Some(UsageRoute::Endpoint),
                Some(scope_a.clone()),
            ),
            &gateway,
            base(),
        );
        let kept_a = history.series(
            &gateway,
            &window(0.25, Some(reset)),
            QuotaCurveSpan::Week,
            Some(&scope_a),
            true,
            base(),
        );
        assert_eq!(
            kept_a
                .points()
                .iter()
                .map(|p| p.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.25]
        );
        let wrong = history.series(
            &gateway,
            &window(0.25, Some(reset)),
            QuotaCurveSpan::Week,
            Some(&scope_b),
            true,
            base(),
        );
        assert!(wrong.points().is_empty());
        history.observe(
            &reading(
                gateway.clone(),
                vec![window(0.60, Some(reset))],
                base() + TimeDelta::seconds(120),
                State::Live,
                false,
                Some(UsageRoute::Endpoint),
                Some(scope_b.clone()),
            ),
            &gateway,
            base() + TimeDelta::seconds(120),
        );
        let kept_b = history.series(
            &gateway,
            &window(0.60, Some(reset)),
            QuotaCurveSpan::Week,
            Some(&scope_b),
            true,
            base() + TimeDelta::seconds(120),
        );
        assert_eq!(
            kept_b
                .points()
                .iter()
                .map(|p| p.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.60]
        );
        let deep_seek = AccountKey::primary(ProviderId::DeepSeek);
        history.observe(
            &live(
                deep_seek.clone(),
                vec![window_with(
                    "balance",
                    Kind::Balance,
                    0.20,
                    None,
                    Some(Estimate::SinceTopUp),
                    None,
                )],
                base(),
            ),
            &deep_seek,
            base(),
        );
        history.observe(
            &live(
                deep_seek.clone(),
                vec![window_with(
                    "balance",
                    Kind::Balance,
                    0.50,
                    None,
                    Some(Estimate::YourBudget),
                    None,
                )],
                base() + TimeDelta::seconds(120),
            ),
            &deep_seek,
            base() + TimeDelta::seconds(120),
        );
        let budget = history.series(
            &deep_seek,
            &window_with(
                "balance",
                Kind::Balance,
                0.50,
                None,
                Some(Estimate::YourBudget),
                None,
            ),
            QuotaCurveSpan::Day,
            None,
            false,
            base() + TimeDelta::seconds(120),
        );
        assert_eq!(
            budget
                .points()
                .iter()
                .map(|p| p.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.50]
        );
    }

    // QuotaHistoryTests.denominatorChanges
    #[test]
    fn denominator_changes() {
        let mut history = QuotaHistory::new();
        let account = AccountKey::primary(ProviderId::DeepSeek);
        let inputs = [
            (pulse_providers::BalanceBasis::Budget, 100., "USD"),
            (pulse_providers::BalanceBasis::Budget, 100., "USD"),
            (pulse_providers::BalanceBasis::Budget, 200., "USD"),
            (pulse_providers::BalanceBasis::Budget, 200., "CNY"),
            (pulse_providers::BalanceBasis::SinceTopUp, 200., "CNY"),
            (pulse_providers::BalanceBasis::SinceTopUp, 250., "CNY"),
        ];
        for (index, (basis, amount, currency)) in inputs.iter().enumerate() {
            let window = crate::balance_ring::BalanceRing::window(
                50.,
                currency,
                *basis,
                Some(*amount),
                *amount,
                false,
            )
            .unwrap();
            let date = base() + TimeDelta::seconds(index as i64 * 120);
            history.observe(
                &live(account.clone(), vec![window.clone()], date),
                &account,
                date,
            );
            let points = history
                .series(&account, &window, QuotaCurveSpan::Week, None, false, date)
                .points();
            assert_eq!(points.len(), if index == 1 { 2 } else { 1 });
            assert!(points.last().unwrap().balance_denominator == window.balance_denominator);
        }
    }

    // QuotaHistoryTests.denseWeek
    #[test]
    fn dense_week() {
        let mut history = QuotaHistory::new();
        let account = AccountKey::primary(ProviderId::Codex);
        let last_index = 7 * 24 * 30;
        let first = window(0.9, None);
        let last = window(0.1, None);
        for index in 0..=last_index {
            let date = base() + TimeDelta::seconds(index as i64 * 120);
            let current = if index < 1800 {
                first.clone()
            } else {
                last.clone()
            };
            history.observe(&live(account.clone(), vec![current], date), &account, date);
        }
        let end = base() + TimeDelta::seconds(7 * 86_400);
        let series = history.series(&account, &last, QuotaCurveSpan::Week, None, false, end);
        assert_eq!(series.first().unwrap().at, base());
        assert_eq!(series.latest().unwrap().at, end);
        assert!(series.points().len() < last_index as usize);
        assert_eq!(series.segments.len(), 2);
        assert_eq!(
            series.segments[0].last().unwrap().at,
            base() + TimeDelta::seconds(1799 * 120)
        );
        assert_eq!(
            series.segments[1].first().unwrap().at,
            base() + TimeDelta::seconds(1800 * 120)
        );
    }

    // QuotaHistoryTests.reviewRegressions (line-only parts)
    #[test]
    fn two_dots_across_reset_and_orphan_expiry() {
        let mut history = QuotaHistory::new();
        let codex = AccountKey::primary(ProviderId::Codex);
        let first_reset = base() + TimeDelta::seconds(3_600);
        let second_reset = base() + TimeDelta::seconds(21_600);
        history.observe(
            &live(codex.clone(), vec![window(0.80, Some(first_reset))], base()),
            &codex,
            base(),
        );
        history.observe(
            &live(
                codex.clone(),
                vec![window(0.05, Some(second_reset))],
                base() + TimeDelta::seconds(4_000),
            ),
            &codex,
            base() + TimeDelta::seconds(4_000),
        );
        let two_dots = history.series(
            &codex,
            &window(0.05, Some(second_reset)),
            QuotaCurveSpan::Day,
            None,
            false,
            base() + TimeDelta::seconds(4_000),
        );
        assert_eq!(two_dots.segments.len(), 2);
        assert!(!two_dots.is_drawable());
        history.observe(
            &live(
                codex.clone(),
                vec![window(0.15, Some(second_reset))],
                base() + TimeDelta::seconds(5_000),
            ),
            &codex,
            base() + TimeDelta::seconds(5_000),
        );
        let active = history.series(
            &codex,
            &window(0.15, Some(second_reset)),
            QuotaCurveSpan::Day,
            None,
            false,
            base() + TimeDelta::seconds(5_000),
        );
        assert!(active.is_drawable());
        let later = base() + TimeDelta::seconds(9 * 86_400);
        let claude = AccountKey::primary(ProviderId::ClaudeCode);
        history.observe(
            &live(
                claude.clone(),
                vec![window(0.10, Some(later + TimeDelta::seconds(3_600)))],
                later,
            ),
            &claude,
            later,
        );
        let expired = history.series(
            &codex,
            &window(0.15, Some(later + TimeDelta::seconds(3_600))),
            QuotaCurveSpan::Week,
            None,
            false,
            later,
        );
        assert!(expired.points().is_empty());
    }

    // QuotaHistoryTests.reviewRegressions: site scope moves clear history.
    #[test]
    fn scope_move_clears_history() {
        let mut history = QuotaHistory::new();
        let minimax = AccountKey::primary(ProviderId::Minimax);
        let scope = UsageScope {
            route: UsageRoute::Endpoint,
            organization: Some("minimax".into()),
            identity: Some("fixture".into()),
        };
        let win = window(0.40, Some(base() + TimeDelta::seconds(3_600)));
        history.observe(
            &reading(
                minimax.clone(),
                vec![win.clone()],
                base(),
                State::Live,
                false,
                Some(UsageRoute::Endpoint),
                Some(scope.clone()),
            ),
            &minimax,
            base(),
        );
        let samples = |history: &QuotaHistory| {
            history
                .series(
                    &minimax,
                    &win,
                    QuotaCurveSpan::Day,
                    Some(&scope),
                    true,
                    base(),
                )
                .points()
                .len()
        };
        assert_eq!(samples(&history), 1);
        history.forget(&minimax);
        assert_eq!(samples(&history), 0);
    }

    // QuotaHistoryTests.compacted, exercised directly with the same bucket rules.
    #[test]
    fn compacts_each_cycle_bucket_to_endpoints_and_extrema() {
        let start = base();
        let points: Vec<Point> = [0.9, 0.5, 0.7, 0.6, 0.2, 0.4]
            .into_iter()
            .enumerate()
            .map(|(i, used)| {
                Point::new(
                    start + TimeDelta::seconds(i as i64 * 60),
                    used,
                    None,
                    None,
                    None,
                    None,
                    0,
                )
            })
            .collect();
        let kept = QuotaHistory::compacted(&points);
        let fractions: Vec<f64> = kept.iter().map(|p| p.used_fraction).collect();
        assert_eq!(fractions, vec![0.9, 0.2, 0.4]);
    }

    fn sample_reading(
        input: &serde_json::Value,
        account: &AccountKey,
        now: Instant,
    ) -> ProviderUsage {
        let report = &input["report"]["json"];
        assert_eq!(report["schemaVersion"].as_i64(), Some(1));
        let mut windows = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        if let Some(limits) = report.get("limits").and_then(serde_json::Value::as_array) {
            for (index, limit) in limits.iter().enumerate() {
                let Some(limit) = limit.as_object() else {
                    continue;
                };
                let fraction = match limit.get("usedPercent").and_then(serde_json::Value::as_f64) {
                    Some(percent) => {
                        if percent.is_finite() && percent >= 0. {
                            Some(percent / 100.)
                        } else {
                            None
                        }
                    }
                    None => match (
                        limit.get("used").and_then(serde_json::Value::as_f64),
                        limit.get("limit").and_then(serde_json::Value::as_f64),
                    ) {
                        (Some(used), Some(total))
                            if used.is_finite()
                                && total.is_finite()
                                && used >= 0.
                                && total > 0. =>
                        {
                            Some(used / total)
                        }
                        _ => None,
                    },
                };
                let Some(fraction) = fraction else {
                    continue;
                };
                let Some(label) = limit.get("label").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                let label = label.trim();
                if label.is_empty() {
                    continue;
                }
                let id = match limit.get("id").and_then(serde_json::Value::as_str) {
                    Some(id) => format!("extension.{}", id.chars().take(64).collect::<String>()),
                    None => format!("extension.{index}"),
                };
                if !seen.insert(id.clone()) {
                    continue;
                }
                let seconds = limit
                    .get("windowSeconds")
                    .and_then(serde_json::Value::as_i64)
                    .filter(|s| *s > 0);
                let resets_at = limit
                    .get("resetsAt")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok())
                    .map(|t| t.with_timezone(&chrono::Utc));
                let mut window = UsageWindow::new(
                    id,
                    Kind::Other {
                        seconds: seconds.unwrap_or(0),
                    },
                    fraction,
                    seconds.unwrap_or(0),
                    resets_at,
                );
                window.reports_length = seconds.is_some();
                window.is_exhausted = fraction >= 1.;
                window.label = Some(label.chars().take(60).collect());
                windows.push(window);
            }
        }
        let balance = report.get("balance").and_then(|b| {
            let amount = b.get("amount")?.as_f64()?;
            let currency = b.get("currency")?.as_str()?.trim().to_uppercase();
            (amount.is_finite()
                && currency.len() == 3
                && currency.bytes().all(|b| b.is_ascii_uppercase()))
            .then_some(crate::CreditAmount { amount, currency })
        });
        let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(now));
        usage.windows = windows;
        usage.plan = report
            .get("plan")
            .and_then(serde_json::Value::as_str)
            .map(|plan| plan.trim().chars().take(60).collect::<String>())
            .filter(|plan| !plan.is_empty());
        if let Some(money) = balance {
            usage.has_balance = true;
            usage.credit_remaining = Some(money);
        }
        usage.origin = Some(UsageRoute::ExtensionProgram);
        usage
    }

    fn history_observe_sample(text: &str) -> serde_json::Value {
        let sample: serde_json::Value = serde_json::from_str(text).unwrap();
        let input = &sample["input"];
        let account: AccountKey = input["account"].as_str().unwrap().parse().unwrap();
        let now = chrono::DateTime::parse_from_rfc3339(input["now"].as_str().unwrap())
            .unwrap()
            .with_timezone(&chrono::Utc);
        let reading = sample_reading(input, &account, now);
        let mut history = QuotaHistory::new();
        history.observe(&reading, &account, now);
        serde_json::from_slice(&history.encode_json().unwrap()).unwrap()
    }

    fn json_equivalent(a: &serde_json::Value, b: &serde_json::Value) -> bool {
        match (a, b) {
            (serde_json::Value::Number(x), serde_json::Value::Number(y)) => x
                .as_f64()
                .is_some_and(|x| y.as_f64().is_some_and(|y| x == y)),
            (serde_json::Value::Array(x), serde_json::Value::Array(y)) => {
                x.len() == y.len() && x.iter().zip(y).all(|(x, y)| json_equivalent(x, y))
            }
            (serde_json::Value::Object(x), serde_json::Value::Object(y)) => {
                x.len() == y.len()
                    && x.iter()
                        .all(|(k, x)| y.get(k).is_some_and(|y| json_equivalent(x, y)))
            }
            _ => a == b,
        }
    }

    // ParitySamples history samples: forward observation matches Swift's export.
    #[test]
    fn matches_history_samples() {
        let limits = history_observe_sample(include_str!(
            "../../../parity/samples/engine-02/history-observe-limits.json"
        ));
        let limits_sample: serde_json::Value = serde_json::from_str(include_str!(
            "../../../parity/samples/engine-02/history-observe-limits.json"
        ))
        .unwrap();
        assert!(json_equivalent(&limits, &limits_sample["expected"]));
        let balance = history_observe_sample(include_str!(
            "../../../parity/samples/engine-02/history-observe-balance.json"
        ));
        let balance_sample: serde_json::Value = serde_json::from_str(include_str!(
            "../../../parity/samples/engine-02/history-observe-balance.json"
        ))
        .unwrap();
        assert!(json_equivalent(&balance, &balance_sample["expected"]));
    }

    // Reverse: Rust's written file is the input disk of the restart sample,
    // and Swift's exported result reproduces it.
    #[test]
    fn writes_history_file_swift_reloads() {
        let disk = history_observe_sample(include_str!(
            "../../../parity/samples/engine-02/history-observe-limits.json"
        ));
        let restart: serde_json::Value = serde_json::from_str(include_str!(
            "../../../parity/samples/engine-02/history-restart.json"
        ))
        .unwrap();
        assert!(json_equivalent(&disk, &restart["input"]["disk"]["json"]));
        assert!(json_equivalent(&disk, &restart["expected"]));
        let bytes = serde_json::to_vec(&disk).unwrap();
        let reloaded = QuotaHistory::from_json(&bytes);
        let actual: serde_json::Value =
            serde_json::from_slice(&reloaded.encode_json().unwrap()).unwrap();
        assert!(json_equivalent(&actual, &disk));
    }

    #[test]
    fn ignores_no_plan_and_cached_failures() {
        let mut history = QuotaHistory::new();
        let account = AccountKey::primary(ProviderId::Qoder);
        history.observe(
            &ProviderUsage::unavailable(account.clone(), crate::Unavailability::QoderNoCredits),
            &account,
            base(),
        );
        assert!(history.accounts_is_empty());
    }
}

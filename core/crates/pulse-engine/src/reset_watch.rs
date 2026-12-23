//! Remembers when an account's limit last turned over.
use crate::{AccountKey, Instant, ProviderUsage, State};
use chrono::TimeDelta;
use std::collections::BTreeMap;

/// What a window looked like when it was last seen live.
#[derive(Clone, Copy)]
pub struct Seen {
    pub fraction: f64,
    pub resets_at: Option<Instant>,
}

/// Takes one live reading's windows into `seen` and says whether any of them
/// turned over since. Windows already past their reset are left out.
pub fn turned_over(
    seen: &mut BTreeMap<String, Seen>,
    windows: &[crate::UsageWindow],
    now: Instant,
) -> bool {
    let mut reset = false;
    for window in windows {
        if window.resets_at.is_some_and(|at| at <= now) {
            continue;
        }
        if let Some(previous) = seen.get(&window.id)
            && window.has_turned_over(previous.fraction, previous.resets_at)
        {
            reset = true;
        }
        seen.insert(
            window.id.clone(),
            Seen {
                fraction: window.used_fraction,
                resets_at: window.resets_at,
            },
        );
    }
    reset
}

#[derive(Default)]
pub struct ResetWatch {
    windows: BTreeMap<String, BTreeMap<String, Seen>>,
    resets: BTreeMap<String, Instant>,
}

impl ResetWatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn forget(&mut self, account: &AccountKey) {
        self.windows.remove(&account.id());
        self.resets.remove(&account.id());
    }

    pub fn observe(&mut self, reading: &ProviderUsage, now: Instant) {
        if reading.state != State::Live {
            return;
        }
        let Some(observed_at) = reading.observed_at else {
            return;
        };
        if now - observed_at > TimeDelta::hours(24) {
            return;
        }
        let id = reading.account.id();
        let mut seen = self.windows.get(&id).cloned().unwrap_or_default();
        if turned_over(&mut seen, &reading.windows, now) {
            self.resets.insert(id.clone(), now);
        }
        self.windows.insert(id, seen);
    }

    pub fn just_reset(&self, account: &AccountKey, within: f64, now: Instant) -> bool {
        let Some(at) = self.resets.get(&account.id()) else {
            return false;
        };
        let elapsed = (now - *at).num_milliseconds() as f64 / 1000.;
        elapsed >= 0. && elapsed <= within
    }

    pub fn just_reset_default(&self, account: &AccountKey, now: Instant) -> bool {
        self.just_reset(account, 20., now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, ProviderId, UsageWindow};
    use chrono::TimeDelta;

    fn now() -> Instant {
        Instant::from_timestamp(1_800_000_000, 0).unwrap()
    }

    fn reading(used: f64, resets_at: Option<Instant>) -> ProviderUsage {
        let window = UsageWindow::new("w", Kind::FiveHour, used, 18_000, resets_at);
        let mut usage = ProviderUsage::new(
            AccountKey::primary(ProviderId::Codex),
            State::Live,
            Some(now()),
        );
        usage.windows = vec![window];
        usage
    }

    // Rules used by ResetWatch: ResetWatch.observe and justReset.
    #[test]
    fn observes_turnover_and_expires() {
        let mut watch = ResetWatch::new();
        let account = AccountKey::primary(ProviderId::Codex);
        watch.observe(&reading(0.8, Some(now() + TimeDelta::hours(1))), now());
        assert!(!watch.just_reset_default(&account, now()));
        watch.observe(
            &reading(0.1, Some(now() + TimeDelta::hours(6))),
            now() + TimeDelta::seconds(10),
        );
        assert!(watch.just_reset_default(&account, now() + TimeDelta::seconds(10)));
        assert!(watch.just_reset(&account, 20., now() + TimeDelta::seconds(30)));
        assert!(!watch.just_reset(&account, 20., now() + TimeDelta::seconds(31)));
        watch.forget(&account);
        assert!(!watch.just_reset_default(&account, now() + TimeDelta::seconds(10)));
    }

    #[test]
    fn ignores_stale_and_old() {
        let mut watch = ResetWatch::new();
        let account = AccountKey::primary(ProviderId::Codex);
        let mut stale = reading(0.8, Some(now() + TimeDelta::hours(1)));
        stale.state = State::Stale;
        watch.observe(&stale, now());
        let mut old = reading(0.8, Some(now() + TimeDelta::hours(1)));
        old.observed_at = Some(now() - TimeDelta::hours(25));
        watch.observe(&old, now());
        watch.observe(&reading(0.1, None), now());
        assert!(!watch.just_reset_default(&account, now()));
    }
}

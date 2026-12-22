//! Pure refresh pacing rules. Mirrors Swift's `UsageStore+Pacing`.
use crate::Instant;
use pulse_model::{AccountKey, ProviderId, ProviderUsage};
use std::collections::{BTreeMap, HashSet};

pub fn timer_wait(primary_waits: &[f64], fixed: Option<f64>, adaptive: f64) -> f64 {
    let base = primary_waits
        .iter()
        .copied()
        .reduce(f64::min)
        .or(fixed)
        .unwrap_or(adaptive);
    base.max(15.)
}

pub const DUE_SLACK: f64 = 1.;
pub const PASS_CEILING: f64 = 180.;

pub fn providers_to_ask(
    accounts: &[AccountKey],
    due_only: bool,
    asked_at: &BTreeMap<String, Instant>,
    interval: impl Fn(ProviderId) -> f64,
    now: Instant,
) -> HashSet<ProviderId> {
    accounts
        .iter()
        .filter(|account| account.is_primary())
        .map(|account| account.provider)
        .filter(|provider| {
            if !due_only {
                return true;
            }
            let Some(asked) = asked_at.get(&AccountKey::primary(*provider).id()) else {
                return true;
            };
            (now - *asked).as_seconds_f64() >= interval(*provider) - DUE_SLACK
        })
        .collect()
}

pub struct BatchResult {
    pub provider: ProviderId,
    pub raw: ProviderUsage,
    pub fetched: ProviderUsage,
}

pub fn did_anything_move(
    results: &[BatchResult],
    previous: &BTreeMap<String, ProviderUsage>,
) -> bool {
    results.iter().any(|result| {
        previous
            .get(&AccountKey::primary(result.provider).id())
            .is_none_or(|before| before.windows != result.fetched.windows)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::{Kind, ProviderUsage, State, UsageWindow};

    // RefreshTimerTests.addedAccountsOnly, automatic, soonestPrimary
    #[test]
    fn timer_waits() {
        assert_eq!(timer_wait(&[], Some(60.), 1_800.), 60.);
        assert_eq!(timer_wait(&[], None, 600.), 600.);
        assert_eq!(timer_wait(&[40., 200.], Some(60.), 1_800.), 40.);
        assert_eq!(timer_wait(&[0.], Some(60.), 1_800.), 15.);
    }

    fn now() -> Instant {
        Instant::from_timestamp(1_800_000_000, 0).unwrap_or(Instant::UNIX_EPOCH)
    }

    fn deep_seek() -> AccountKey {
        AccountKey::primary(ProviderId::DeepSeek)
    }

    fn claude() -> AccountKey {
        AccountKey::primary(ProviderId::ClaudeCode)
    }

    fn asked(seconds: f64) -> BTreeMap<String, Instant> {
        let at = now() - chrono::TimeDelta::milliseconds((seconds * 1000.) as i64);
        BTreeMap::from([(deep_seek().id(), at), (claude().id(), at)])
    }

    fn to_ask(due_only: bool, asked_at: BTreeMap<String, Instant>) -> HashSet<ProviderId> {
        providers_to_ask(
            &[deep_seek(), claude()],
            due_only,
            &asked_at,
            |provider| {
                if provider == ProviderId::DeepSeek {
                    crate::adaptive_refresh::UNWATCHED_CEILING
                } else {
                    crate::adaptive_refresh::CEILING
                }
            },
            now(),
        )
    }

    // RefreshPacingTests.onlyTheTimerHonoursTheCadence
    #[test]
    fn only_the_timer_honours_the_cadence() {
        assert_eq!(
            to_ask(false, asked(1.)),
            HashSet::from([ProviderId::DeepSeek, ProviderId::ClaudeCode])
        );
    }

    // RefreshPacingTests.theTimerAsksWhatIsDue
    #[test]
    fn the_timer_asks_what_is_due() {
        assert_eq!(
            to_ask(true, asked(6. * 60.)),
            HashSet::from([ProviderId::DeepSeek])
        );
        assert!(to_ask(true, asked(60.)).is_empty());
        assert_eq!(
            to_ask(true, asked(31. * 60.)),
            HashSet::from([ProviderId::DeepSeek, ProviderId::ClaudeCode])
        );
    }

    // RefreshPacingTests.neverAskedIsDue
    #[test]
    fn never_asked_is_due() {
        assert_eq!(
            to_ask(true, BTreeMap::new()),
            HashSet::from([ProviderId::DeepSeek, ProviderId::ClaudeCode])
        );
    }

    // RefreshPacingTests.theSlackCoversAnEarlyTick
    #[test]
    fn the_slack_covers_an_early_tick() {
        let just_short = crate::adaptive_refresh::UNWATCHED_CEILING - DUE_SLACK / 2.;
        assert!(to_ask(true, asked(just_short)).contains(&ProviderId::DeepSeek));
    }

    fn reading(provider: ProviderId, used: f64, observed_at: Instant) -> ProviderUsage {
        let mut usage = ProviderUsage::new(
            AccountKey::primary(provider),
            State::Live,
            Some(observed_at),
        );
        usage.windows = vec![UsageWindow::new(
            "devin-daily",
            Kind::Daily,
            used,
            86_400,
            None,
        )];
        usage
    }

    fn result(provider: ProviderId, used: f64, observed_at: Instant) -> BatchResult {
        let after = reading(provider, used, observed_at);
        BatchResult {
            provider,
            raw: after.clone(),
            fetched: after,
        }
    }

    // RefreshPacingTests.aMoveCounts
    #[test]
    fn a_move_counts() {
        let before = reading(ProviderId::Devin, 0.1, now());
        let results = [result(ProviderId::Devin, 0.4, now())];
        assert!(did_anything_move(
            &results,
            &BTreeMap::from([(before.account.id(), before)])
        ));
    }

    // RefreshPacingTests.observedAtDoesNotCountAsAMove
    #[test]
    fn observed_at_does_not_count_as_a_move() {
        let before = reading(ProviderId::Devin, 0.4, now());
        let results = [result(
            ProviderId::Devin,
            0.4,
            now() + chrono::TimeDelta::seconds(60),
        )];
        assert!(!did_anything_move(
            &results,
            &BTreeMap::from([(before.account.id(), before)])
        ));
    }

    // RefreshPacingTests.noResultsNoMove
    #[test]
    fn no_results_no_move() {
        let before = reading(ProviderId::Devin, 0.4, now());
        assert!(!did_anything_move(
            &[],
            &BTreeMap::from([(before.account.id(), before)])
        ));
    }

    // RefreshPacingTests.everyProviderCanMove
    #[test]
    fn every_provider_can_move() {
        for provider in ProviderId::ALL {
            if *provider == ProviderId::PulseExtension {
                continue;
            }
            let before = reading(*provider, 0.1, now());
            let results = [result(*provider, 0.4, now())];
            assert!(
                did_anything_move(&results, &BTreeMap::from([(before.account.id(), before)])),
                "{:?} moves were not counted",
                provider
            );
        }
    }

    // RefreshPacingTests.aFirstReadingCounts
    #[test]
    fn a_first_reading_counts() {
        assert!(did_anything_move(
            &[result(ProviderId::Devin, 0.4, now())],
            &BTreeMap::new()
        ));
    }
}

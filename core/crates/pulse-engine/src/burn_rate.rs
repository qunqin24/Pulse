//! Forecasts whether a limit will run out before its window resets.
use crate::{Instant, Kind, ProviderUsage, State, UsageWindow};

/// One forecast for a window, stated only while the evidence supports it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub exhausts_before_reset: bool,
    pub time_to_exhaustion: Option<f64>,
}

pub struct BurnRate;

impl BurnRate {
    /// Nothing is said about a window barely open.
    pub const MINIMUM_ELAPSED: f64 = 0.03;
    /// A prediction further out than this is not shown.
    pub const HORIZON: f64 = 2. * 3600.;

    pub fn reading_for_window(
        window: &UsageWindow,
        observed_at: Instant,
        now: Instant,
    ) -> Option<Reading> {
        if observed_at > now {
            return None;
        }
        let elapsed = window.elapsed_fraction(observed_at)?;
        let resets_at = window.resets_at?;
        if elapsed < Self::MINIMUM_ELAPSED {
            return None;
        }
        let used = clamp_unit(window.used_fraction);
        if used >= 1. && !window.is_spent() {
            return None;
        }
        let until_reset = seconds(resets_at - observed_at);
        if until_reset <= 0. {
            return None;
        }
        if resets_at <= now {
            return None;
        }
        let elapsed_seconds = window.window_seconds as f64 - until_reset;
        if elapsed_seconds <= 0. {
            return None;
        }
        let per_hour = used / elapsed_seconds * 3600.;
        if used >= 1. || per_hour <= 0. {
            return Some(Reading {
                exhausts_before_reset: used >= 1.,
                time_to_exhaustion: if used >= 1. { Some(0.) } else { None },
            });
        }
        let until_empty = (1. - used) / per_hour * 3600.;
        let first = until_empty < until_reset;
        let age = seconds(now - observed_at);
        if first && until_empty <= age {
            return None;
        }
        Some(Reading {
            exhausts_before_reset: first,
            time_to_exhaustion: (first && until_empty - age <= Self::HORIZON)
                .then_some(until_empty - age),
        })
    }

    pub fn reading_for_usage(
        usage: &ProviderUsage,
        window: &UsageWindow,
        now: Instant,
    ) -> Option<Reading> {
        if usage.state != State::Live || usage.is_cached {
            return None;
        }
        let observed_at = usage.observed_at?;
        Self::reading_for_window(window, observed_at, now)
    }

    pub fn reading_for_window_now(window: &UsageWindow, now: Instant) -> Option<Reading> {
        Self::reading_for_window(window, now, now)
    }

    /// Whether a window that keeps its kind is an ordinary limit.
    pub fn is_forecastable(window: &UsageWindow) -> bool {
        matches!(
            window.kind,
            Kind::FiveHour
                | Kind::Weekly
                | Kind::Spend
                | Kind::Daily
                | Kind::Monthly
                | Kind::Messages
                | Kind::Credits
                | Kind::SharedCredits
                | Kind::PlanCredits
                | Kind::DedicatedCredits
                | Kind::RewardCredits
                | Kind::Other { .. }
        )
    }
}

fn seconds(d: chrono::TimeDelta) -> f64 {
    d.num_milliseconds() as f64 / 1000.
}

fn clamp_unit(value: f64) -> f64 {
    if value < 0. {
        0.
    } else if value > 1. {
        1.
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AccountKey, Estimate, ProviderId};
    use chrono::TimeDelta;

    // BurnRateTests: tests below mirror the Swift suite's original values.
    fn t0() -> Instant {
        Instant::from_timestamp(1_000_000, 0).unwrap()
    }

    fn make_window(used: f64, resets_after: f64) -> UsageWindow {
        UsageWindow {
            resets_at: Some(t0() + TimeDelta::milliseconds((resets_after * 1000.) as i64)),
            reports_length: true,
            ..UsageWindow::new("window", Kind::FiveHour, used, 5 * 3600, None)
        }
    }

    // BurnRateTests.usesObservationMoment
    #[test]
    fn uses_observation_moment() {
        let window = make_window(0.25, 4. * 3600.);
        let later = t0() + TimeDelta::seconds(1800);
        let reading = BurnRate::reading_for_window(&window, t0(), later).unwrap();
        assert!(reading.exhausts_before_reset);
        assert_eq!(reading.time_to_exhaustion, None);
        let closer = BurnRate::reading_for_window(&window, t0(), t0() + TimeDelta::seconds(4200));
        assert_eq!(closer.unwrap().time_to_exhaustion, Some(6600.));
        let drifted = BurnRate::reading_for_window_now(&window, later);
        assert!(!drifted.unwrap().exhausts_before_reset);
    }

    // BurnRateTests.expiresWhenPredictedMomentPasses
    #[test]
    fn expires_when_predicted_moment_passes() {
        let window = make_window(0.5, 4. * 3600.);
        let after_ten = BurnRate::reading_for_window(&window, t0(), t0() + TimeDelta::seconds(600))
            .unwrap();
        assert_eq!(after_ten.time_to_exhaustion, Some(3000.));
        assert!(after_ten.exhausts_before_reset);
        let after_59 =
            BurnRate::reading_for_window(&window, t0(), t0() + TimeDelta::seconds(59 * 60))
                .unwrap();
        assert_eq!(after_59.time_to_exhaustion, Some(60.));
        assert_eq!(
            BurnRate::reading_for_window(&window, t0(), t0() + TimeDelta::seconds(3600)),
            None
        );
        assert_eq!(
            BurnRate::reading_for_window(&window, t0(), t0() + TimeDelta::seconds(2 * 3600)),
            None
        );
    }

    // BurnRateTests.windowResetExpiresPrediction
    #[test]
    fn window_reset_expires_prediction() {
        let window = make_window(0.25, 4. * 3600.);
        assert_eq!(
            BurnRate::reading_for_window(&window, t0(), t0() + TimeDelta::seconds(4 * 3600 + 1)),
            None
        );
        assert_eq!(
            BurnRate::reading_for_window(&window, t0(), t0() + TimeDelta::seconds(4 * 3600)),
            None
        );
    }

    // BurnRateTests.staleCacheWithheld
    #[test]
    fn stale_cache_withheld() {
        let window = make_window(0.5, 4. * 3600.);
        let now = t0() + TimeDelta::seconds(600);
        let usage = |state| ProviderUsage {
            state,
            ..ProviderUsage::new(
                AccountKey::primary(ProviderId::ClaudeCode),
                State::Live,
                Some(t0()),
            )
        };
        let mut live_usage = usage(State::Live);
        live_usage.windows = vec![window.clone()];
        let live = BurnRate::reading_for_usage(&live_usage, &window, now).unwrap();
        assert_eq!(live.time_to_exhaustion, Some(3000.));
        let mut stale = live_usage.clone();
        stale.state = State::Stale;
        assert_eq!(BurnRate::reading_for_usage(&stale, &window, now), None);
        let mut unavailable = live_usage.clone();
        unavailable.state = State::Unavailable {
            reason: crate::Unavailability::Unreachable,
        };
        assert_eq!(BurnRate::reading_for_usage(&unavailable, &window, now), None);
        let _ = Estimate::PlanPrice;
        let _ = usage(State::Stale);
    }

    // BurnRateTests.liveAtObservationUnchanged
    #[test]
    fn live_at_observation_unchanged() {
        let window = make_window(0.25, 4. * 3600.);
        assert_eq!(
            BurnRate::reading_for_window(&window, t0(), t0()),
            BurnRate::reading_for_window_now(&window, t0())
        );
    }

    // Silence warning for helper only exercised in tests.
    #[test]
    fn kind_is_forecastable() {
        assert!(BurnRate::is_forecastable(&make_window(0.1, 3600.)));
        assert!(!BurnRate::is_forecastable(&UsageWindow::new(
            "balance",
            Kind::Balance,
            0.1,
            3600,
            None
        )));
    }
}
